//! One application form (`applications/<form>`, or `applications/new`),
//! ported from the web's `applications/ApplicationFormPage.tsx` (+
//! `rules.ts` `emptyForm`/`formProblems`, `labels.tsx` `formProblem`,
//! `applicationApi.ts` `formBody`/`changedOnly`, and the question editing of
//! `tickets/FormBuilder.tsx` + `tickets/form.ts` `fieldOf`/`isRequired`):
//! its title and description, its questions, the roles it gives, its
//! reviewers, who may apply and how often, and its panel message. Beside
//! it, the form as people will see it. Saved with the page's save bar.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputState, TextareaState},
    menu::PopupMenuItem,
    notification::Notification,
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::api::seg;
use zrzur_i18n::{t, t_ctx};

use super::applications::{questions_of, role_chips, strings};
use super::joining::{channel_label, server_channels, server_path, text_channels};
use super::layout::{
    self, Need, SaveBar, anchor, bits, field, have, is_owner, missing, my_ranking, navigate,
    page_stack, with_aside,
};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::pages::applications as apps;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{api_call, arg, colors, tf};

const MAX_TITLE: usize = 64;
const MAX_DESCRIPTION: usize = 1000;
const MAX_COOLDOWN: i64 = 90;
const MAX_PENDING: i64 = 1000;
const DEFAULT_PENDING: i64 = 50;
const MAX_AGE_DAYS: i64 = 3650;
const MAX_QUESTIONS: usize = 25;
const MAX_FORM_BLOCKS: usize = 50;
/// The most choices a menu offers; one or several choices take ten
const MAX_OPTIONS: usize = 25;
const MAX_GROUP_OPTIONS: usize = 10;
const FORM_ID: &str = "za:form";

/// `FieldKind`, in the builder's order.
const KINDS: [&str; 10] = [
    "Short",
    "Paragraph",
    "StringSelect",
    "RadioGroup",
    "CheckboxGroup",
    "Checkbox",
    "UserSelect",
    "RoleSelect",
    "ChannelSelect",
    "FileUpload",
];

fn kind_label(kind: &str) -> String {
    match kind {
        "Short" => t("Short answer"),
        "Paragraph" => t("Long answer"),
        "StringSelect" => t("Menu"),
        "RadioGroup" => t("One choice"),
        "CheckboxGroup" => t("Several choices"),
        "Checkbox" => t("A checkbox"),
        "UserSelect" => t("Members"),
        "RoleSelect" => t("Roles"),
        "ChannelSelect" => t("Channels"),
        _ => t("Pictures and files"),
    }
    .into_owned()
}

/// `KIND_ICONS`
fn kind_icon(kind: &str) -> L {
    match kind {
        "Short" => L::Type,
        "Paragraph" => L::MessageSquareText,
        "StringSelect" => L::List,
        "RadioGroup" => L::CircleDot,
        "CheckboxGroup" => L::ListChecks,
        "Checkbox" => L::SquareCheck,
        "UserSelect" => L::User,
        "RoleSelect" => L::Shield,
        "ChannelSelect" => L::Hash,
        _ => L::Image,
    }
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// `kindOf`
fn kind_of(c: &Value) -> &'static str {
    match s(c, "type") {
        "TextInput" => {
            if s(c, "style") == "Paragraph" {
                "Paragraph"
            } else {
                "Short"
            }
        }
        other => KINDS
            .iter()
            .find(|k| **k == other)
            .copied()
            .unwrap_or("Short"),
    }
}

fn options(c: &Value) -> Vec<Value> {
    c.get("options")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn is_choice(kind: &str) -> bool {
    matches!(kind, "StringSelect" | "RadioGroup" | "CheckboxGroup")
}

fn max_options(kind: &str) -> usize {
    if matches!(kind, "RadioGroup" | "CheckboxGroup") {
        MAX_GROUP_OPTIONS
    } else {
        MAX_OPTIONS
    }
}

fn min_options(kind: &str) -> usize {
    if kind == "RadioGroup" { 2 } else { 1 }
}

/// `uid`: a short random id.
fn uid() -> String {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "{:06x}",
        (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40
    )
}

/// `fieldOf`: a field of this kind, keeping what can be kept of the one before.
fn field_of(kind: &str, before: Option<&Value>) -> Value {
    let custom_id = before
        .map(|b| s(b, "custom_id").to_owned())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| format!("field-{}", uid()));
    let kept: Vec<Value> = before
        .map(options)
        .unwrap_or_default()
        .into_iter()
        .take(MAX_GROUP_OPTIONS)
        .collect();
    let choices = if kept.is_empty() {
        json!([{ "label": t("First choice"), "value": "first" }, { "label": t("Second choice"), "value": "second" }])
    } else {
        json!(kept)
    };
    match kind {
        "Short" | "Paragraph" => json!({
            "type": "TextInput", "custom_id": custom_id, "style": kind, "label": "", "required": true,
            "max_length": if kind == "Paragraph" { 1000 } else { 100 },
        }),
        "StringSelect" => {
            json!({ "type": "StringSelect", "custom_id": custom_id, "options": choices, "min_values": 1, "max_values": 1 })
        }
        "RadioGroup" => {
            json!({ "type": "RadioGroup", "custom_id": custom_id, "options": choices, "required": true })
        }
        "CheckboxGroup" => {
            let n = choices.as_array().map(Vec::len).unwrap_or(2);
            json!({ "type": "CheckboxGroup", "custom_id": custom_id, "options": choices, "min_values": 0, "max_values": n, "required": false })
        }
        "Checkbox" => json!({ "type": "Checkbox", "custom_id": custom_id }),
        "FileUpload" => json!({
            "type": "FileUpload", "custom_id": custom_id, "required": true, "min_values": 1, "max_values": 1, "file_types": ["image"],
        }),
        other => json!({ "type": other, "custom_id": custom_id, "min_values": 1, "max_values": 1 }),
    }
}

/// `isRequired`
fn is_required(c: &Value) -> bool {
    match s(c, "type") {
        "TextInput" | "RadioGroup" | "CheckboxGroup" | "FileUpload" => {
            c.get("required").and_then(Value::as_bool).unwrap_or(true)
        }
        "Checkbox" => false,
        _ => c.get("min_values").and_then(Value::as_i64).unwrap_or(1) > 0,
    }
}

/// `withRequired`
fn with_required(c: &mut Value, required: bool) {
    let min = |c: &Value| c.get("min_values").and_then(Value::as_i64).unwrap_or(1);
    match s(c, "type") {
        "TextInput" | "RadioGroup" | "CheckboxGroup" => c["required"] = json!(required),
        "Checkbox" => {}
        "FileUpload" => {
            let m = if required { min(c).max(1) } else { 0 };
            c["required"] = json!(required);
            c["min_values"] = json!(m);
        }
        _ => {
            let m = if required { min(c).max(1) } else { 0 };
            c["min_values"] = json!(m);
        }
    }
}

/// The form's parts that are not typed in boxes.
#[derive(Clone, PartialEq)]
struct Draft {
    /// The blocks (`form.components`); a field's label and its choices'
    /// words live in the boxes until [`FormPage::current`] reads them.
    blocks: Vec<Value>,
    open: bool,
    roles_on_accept: Vec<String>,
    reviewer_roles: Vec<String>,
    roles_any: Vec<String>,
}

/// One form as the boxes start from it (`emptyForm` for a new one).
struct Start {
    title: String,
    description: String,
    draft: Draft,
    age: i64,
    member: i64,
    cooldown: i64,
    pending: i64,
}

fn start_of(form: Option<&Value>) -> Start {
    let Some(f) = form else {
        return Start {
            title: String::new(),
            description: String::new(),
            draft: Draft {
                blocks: vec![],
                open: true,
                roles_on_accept: vec![],
                reviewer_roles: vec![],
                roles_any: vec![],
            },
            age: 0,
            member: 0,
            cooldown: 7,
            pending: DEFAULT_PENDING,
        };
    };
    let req = f.get("requirements").cloned().unwrap_or(Value::Null);
    let num = |v: Option<&Value>, d: i64| v.and_then(Value::as_i64).unwrap_or(d);
    Start {
        title: s(f, "title").to_owned(),
        description: s(f, "description").to_owned(),
        draft: Draft {
            blocks: f
                .get("form")
                .and_then(|x| x.get("components"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            open: f.get("open").and_then(Value::as_bool) == Some(true),
            roles_on_accept: strings(f.get("roles_on_accept")),
            reviewer_roles: strings(f.get("reviewer_roles")),
            roles_any: strings(req.get("roles_any")),
        },
        age: num(req.get("min_account_age_days"), 0),
        member: num(req.get("min_member_days"), 0),
        cooldown: num(f.get("cooldown_days"), 0),
        pending: num(f.get("max_pending"), DEFAULT_PENDING),
    }
}

/// `formBody`: what a create or edit sends.
fn body_of(
    title: &str,
    description: &str,
    d: &Draft,
    age: i64,
    member: i64,
    cooldown: i64,
    pending: i64,
) -> Value {
    // empty words are dropped and empty settings left out, as for tickets
    let blocks: Vec<Value> = d
        .blocks
        .iter()
        .filter(|b| s(b, "type") != "Text" || !s(b, "content").trim().is_empty())
        .map(|b| {
            if s(b, "type") == "Text" {
                return json!({ "type": "Text", "content": s(b, "content").trim() });
            }
            if s(b, "type") != "Field" {
                return b.clone();
            }
            let mut c = b.get("component").cloned().unwrap_or(json!({}));
            if let Some(o) = c.as_object_mut() {
                o.retain(|_, v| !(v.is_null() || v.as_str() == Some("")));
            }
            let mut out = json!({ "type": "Field", "label": s(b, "label").trim(), "component": c });
            let desc = s(b, "description").trim();
            if !desc.is_empty() {
                out["description"] = json!(desc);
            }
            out
        })
        .collect();
    let title = title.trim();
    let short: String = title.chars().take(45).collect();
    json!({
        "title": title,
        // an empty text removes the description
        "description": description.trim(),
        "form": { "custom_id": FORM_ID, "title": short, "components": blocks },
        "roles_on_accept": d.roles_on_accept,
        "reviewer_roles": d.reviewer_roles,
        "requirements": { "min_account_age_days": age, "min_member_days": member, "roles_any": d.roles_any },
        "cooldown_days": cooldown,
        "max_pending": pending,
        "open": d.open,
    })
}

/// `changedOnly`: only what changed in an edit.
fn changed_only(next: &Value, before: &Value) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(o) = next.as_object() {
        for (k, v) in o {
            if before.get(k) != Some(v) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    Value::Object(out)
}

/// `clamp`: a whole number within bounds, from a box.
fn clamp(text: &str, min: i64, max: i64) -> i64 {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .map(|n| (n.floor() as i64).clamp(min, max))
        .unwrap_or(min)
}

pub struct ApplicationFormPage {
    state: Entity<AppState>,
    store: Entity<apps::AppsStore>,
    server: String,
    /// "new" until a new form is saved
    form_id: String,
    /// The form as saved (its body), once loaded; `None` while loading
    base: Option<Value>,
    draft: Draft,
    title: Entity<InputState>,
    description: Entity<TextareaState>,
    age: Entity<InputState>,
    member: Entity<InputState>,
    cooldown: Entity<InputState>,
    pending_max: Entity<InputState>,
    /// A field's question, by its custom id
    labels: HashMap<String, Entity<InputState>>,
    /// A choice's words, by "<custom id>#<value>"
    choices: HashMap<String, Entity<InputState>>,
    panel_channel: String,
    panel_label: Entity<InputState>,
    question_limit: Option<usize>,
    role_limit: Option<usize>,
    saving: bool,
    posting: bool,
    error: Option<String>,
}

impl ApplicationFormPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        form_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input =
            |cx: &mut Context<Self>, window: &mut Window, value: String, placeholder: String| {
                let e = cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(value)
                        .placeholder(placeholder)
                });
                cx.observe(&e, |_, _, cx| cx.notify()).detach();
                e
            };
        let title = input(
            cx,
            window,
            String::new(),
            t("Staff application").into_owned(),
        );
        let description = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 12)
                .placeholder(t("What this is for and what you expect.").into_owned())
        });
        cx.observe(&description, |_, _, cx| cx.notify()).detach();
        let age = input(cx, window, "0".into(), String::new());
        let member = input(cx, window, "0".into(), String::new());
        let cooldown = input(cx, window, "7".into(), String::new());
        let pending_max = input(cx, window, DEFAULT_PENDING.to_string(), String::new());
        let panel_label = input(
            cx,
            window,
            String::new(),
            t_ctx("server applications", "Apply").into_owned(),
        );
        apps::server_forms(&state, &server, false, cx);
        let store = apps::store(cx);
        cx.observe_in(&store.clone(), window, |this: &mut Self, _, window, cx| {
            this.take_stored(window, cx);
            cx.notify();
        })
        .detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `appform-title <text>`, `appform-add <kind>`, `appform-question <n> <text>`,
        // `appform-open`, `appform-save`, `appform-reset`, `appform-delete`, `appform-delete-now`,
        // `appform-panel <channel>`, `appform-post`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let arg = cmd.arg.trim().to_owned();
                    match cmd.name.as_str() {
                        "appform-title" => {
                            this.title.update(cx, |i, cx| i.set_value(arg, window, cx))
                        }
                        "appform-add" => this.add(&arg, window, cx),
                        "appform-question" => {
                            let mut it = arg.splitn(2, ' ');
                            let n: usize = it.next().and_then(|n| n.parse().ok()).unwrap_or(1);
                            let text = it.next().unwrap_or_default().to_owned();
                            let ids: Vec<String> = this.field_ids();
                            if let Some(id) = ids.get(n.saturating_sub(1))
                                && let Some(input) = this.labels.get(id).cloned()
                            {
                                input.update(cx, |i, cx| i.set_value(text, window, cx));
                            }
                        }
                        "appform-open" => {
                            this.draft.open = !this.draft.open;
                            cx.notify();
                        }
                        "appform-save" => this.save(window, cx),
                        "appform-reset" => this.reset(window, cx),
                        "appform-delete" => this.ask_delete(window, cx),
                        "appform-delete-now" => this.remove(cx),
                        "appform-panel" => {
                            this.panel_channel = arg;
                            cx.notify();
                        }
                        "appform-post" => this.post_panel(window, cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            store,
            server,
            form_id,
            base: None,
            draft: start_of(None).draft,
            title,
            description,
            age,
            member,
            cooldown,
            pending_max,
            labels: HashMap::new(),
            choices: HashMap::new(),
            panel_channel: String::new(),
            panel_label,
            question_limit: None,
            role_limit: None,
            saving: false,
            posting: false,
            error: None,
        };
        this.take_stored(window, cx);
        this.load_perks(cx);
        this
    }

    fn is_new(&self) -> bool {
        self.form_id == "new"
    }

    /// The form as stored (an empty one for a new form); `None` while the
    /// list loads, or when the form is gone.
    fn stored(&self, cx: &App) -> Option<Value> {
        if self.is_new() {
            return Some(Value::Null);
        }
        self.store
            .read(cx)
            .forms(&self.server)
            .and_then(|l| l.form(&self.form_id).cloned())
    }

    /// `createFormDraft`: the boxes take the saved form once it has loaded.
    fn take_stored(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.base.is_some() {
            return;
        }
        let Some(stored) = self.stored(cx) else {
            return;
        };
        let form = (!stored.is_null()).then_some(&stored);
        let st = start_of(form);
        self.panel_channel = form
            .and_then(|f| f.get("panel"))
            .and_then(|p| p.get("channel"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        self.fill(st, window, cx);
        self.base = Some(self.current(cx));
    }

    fn fill(&mut self, st: Start, window: &mut Window, cx: &mut Context<Self>) {
        self.title
            .update(cx, |i, cx| i.set_value(st.title, window, cx));
        self.description
            .update(cx, |i, cx| i.set_value(st.description, window, cx));
        for (input, v) in [
            (&self.age, st.age),
            (&self.member, st.member),
            (&self.cooldown, st.cooldown),
            (&self.pending_max, st.pending),
        ] {
            input.update(cx, |i, cx| i.set_value(v.to_string(), window, cx));
        }
        self.labels.clear();
        self.choices.clear();
        self.draft = st.draft;
        let blocks = self.draft.blocks.clone();
        for b in &blocks {
            self.ensure_inputs(b, window, cx);
        }
    }

    /// The boxes of one field: its question and its choices' words.
    fn ensure_inputs(&mut self, block: &Value, window: &mut Window, cx: &mut Context<Self>) {
        if s(block, "type") != "Field" {
            return;
        }
        let c = block.get("component").cloned().unwrap_or(Value::Null);
        let id = s(&c, "custom_id").to_owned();
        if !self.labels.contains_key(&id) {
            let label = s(block, "label").to_owned();
            let e = cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(label)
                    .placeholder(t("What is your order number?").into_owned())
            });
            cx.observe(&e, |_, _, cx| cx.notify()).detach();
            self.labels.insert(id.clone(), e);
        }
        for o in options(&c) {
            let key = format!("{id}#{}", s(&o, "value"));
            if !self.choices.contains_key(&key) {
                let words = s(&o, "label").to_owned();
                let e = cx.new(|cx| InputState::new(window, cx).default_value(words));
                cx.observe(&e, |_, _, cx| cx.notify()).detach();
                self.choices.insert(key, e);
            }
        }
    }

    fn field_ids(&self) -> Vec<String> {
        self.draft
            .blocks
            .iter()
            .filter(|b| s(b, "type") == "Field")
            .map(|b| s(b.get("component").unwrap_or(&Value::Null), "custom_id").to_owned())
            .collect()
    }

    /// The draft with the boxes' words in it.
    fn blocks_now(&self, cx: &App) -> Vec<Value> {
        self.draft
            .blocks
            .iter()
            .map(|b| {
                if s(b, "type") != "Field" {
                    return b.clone();
                }
                let mut b = b.clone();
                let id = s(b.get("component").unwrap_or(&Value::Null), "custom_id").to_owned();
                if let Some(i) = self.labels.get(&id) {
                    b["label"] = json!(i.read(cx).value().to_string());
                }
                if let Some(list) = b
                    .get_mut("component")
                    .and_then(|c| c.get_mut("options"))
                    .and_then(Value::as_array_mut)
                {
                    for o in list.iter_mut() {
                        let key = format!("{id}#{}", s(o, "value"));
                        if let Some(i) = self.choices.get(&key) {
                            o["label"] = json!(i.read(cx).value().to_string());
                        }
                    }
                }
                b
            })
            .collect()
    }

    /// What the page would save (`formBody(draft())`).
    fn current(&self, cx: &App) -> Value {
        let mut d = self.draft.clone();
        d.blocks = self.blocks_now(cx);
        let v = |i: &Entity<InputState>| i.read(cx).value().to_string();
        body_of(
            &v(&self.title),
            &self.description.read(cx).value().to_string(),
            &d,
            clamp(&v(&self.age), 0, MAX_AGE_DAYS),
            clamp(&v(&self.member), 0, MAX_AGE_DAYS),
            clamp(&v(&self.cooldown), 0, MAX_COOLDOWN),
            clamp(&v(&self.pending_max), 1, MAX_PENDING),
        )
    }

    fn dirty(&self, cx: &App) -> bool {
        self.base.as_ref().is_some_and(|b| *b != self.current(cx))
    }

    fn stored_question_count(&self, cx: &App) -> usize {
        self.stored(cx)
            .map(|f| questions_of(f.get("form").unwrap_or(&Value::Null)).len())
            .unwrap_or(0)
    }

    /// A server that lost its level keeps what it had; only more is refused.
    fn question_max(&self, cx: &App) -> usize {
        MAX_QUESTIONS.min(
            self.question_limit
                .unwrap_or(MAX_QUESTIONS)
                .max(self.stored_question_count(cx)),
        )
    }

    fn role_max(&self, cx: &App) -> Option<usize> {
        let had = self
            .stored(cx)
            .map(|f| strings(f.get("roles_on_accept")).len())
            .unwrap_or(0);
        self.role_limit.map(|m| m.max(had))
    }

    /// `formProblems` and the questions' own rules, in words.
    fn problems(&self, cx: &App) -> Vec<String> {
        let body = self.current(cx);
        let mut out = vec![];
        let title = s(&body, "title");
        if title.is_empty() {
            out.push(t("The form needs a title.").into_owned());
        }
        if title.chars().count() > MAX_TITLE {
            out.push(t("The title is at most 64 characters.").into_owned());
        }
        if s(&body, "description").chars().count() > MAX_DESCRIPTION {
            out.push(t("The description is at most 1000 characters.").into_owned());
        }
        let questions = questions_of(&body["form"]);
        if questions.is_empty() {
            out.push(t("Add at least one question.").into_owned());
        }
        if questions.len() > self.question_max(cx) {
            out.push(
                t("This form has more questions than the server's level allows.").into_owned(),
            );
        }
        if self
            .role_max(cx)
            .is_some_and(|m| self.draft.roles_on_accept.len() > m)
        {
            out.push(t("More roles are given than the server's level allows.").into_owned());
        }
        let mut label = false;
        let mut choices = false;
        for q in &questions {
            if s(q, "label").trim().is_empty() {
                label = true;
            }
            let c = q.get("component").cloned().unwrap_or(Value::Null);
            let kind = kind_of(&c);
            if is_choice(kind) {
                let list = options(&c);
                let mut values: Vec<&str> = list.iter().map(|o| s(o, "value")).collect();
                let bad = list.is_empty()
                    || list.iter().any(|o| {
                        s(o, "label").trim().is_empty() || s(o, "value").trim().is_empty()
                    })
                    || {
                        values.sort();
                        values.windows(2).any(|w| w[0] == w[1])
                    }
                    || list.len() < min_options(kind)
                    || list.len() > max_options(kind);
                if bad {
                    choices = true;
                }
            }
        }
        if label {
            out.push(t("Every field needs a question.").into_owned());
        }
        if choices {
            out.push(t("Every choice needs words and a value of its own.").into_owned());
        }
        out
    }

    /// `serverPerks`: how many questions and roles the server's level allows.
    fn load_perks(&mut self, cx: &mut Context<Self>) {
        let path = format!("{}/perks", server_path(&self.server));
        api_call(
            &self.state,
            cx,
            move |api| async move { api.get::<Value>(&path).await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    let n = |k: &str| v.get(k).and_then(Value::as_u64).map(|n| n as usize);
                    this.question_limit = n("application_questions");
                    this.role_limit = n("application_roles");
                    cx.notify();
                }
            },
        );
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stored = self.stored(cx);
        let form = stored.as_ref().filter(|f| !f.is_null());
        let st = start_of(form);
        self.fill(st, window, cx);
        self.error = None;
        cx.notify();
    }

    // -------------------------------------------------------- the questions

    fn add(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        let kind = KINDS
            .iter()
            .find(|k| **k == kind)
            .copied()
            .unwrap_or("Short");
        if self.field_ids().len() >= self.question_max(cx)
            || self.draft.blocks.len() >= MAX_FORM_BLOCKS
        {
            return;
        }
        let block = json!({ "type": "Field", "label": "", "component": field_of(kind, None) });
        self.ensure_inputs(&block, window, cx);
        self.draft.blocks.push(block);
        cx.notify();
    }

    fn set_kind(&mut self, index: usize, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        let blocks = self.blocks_now(cx);
        let Some(b) = blocks.get(index) else { return };
        let next = field_of(kind, b.get("component"));
        self.draft.blocks = blocks;
        self.draft.blocks[index]["component"] = next;
        let b = self.draft.blocks[index].clone();
        self.ensure_inputs(&b, window, cx);
        cx.notify();
    }

    fn move_block(&mut self, index: usize, by: isize, cx: &mut Context<Self>) {
        let to = index as isize + by;
        if to < 0 || to as usize >= self.draft.blocks.len() {
            return;
        }
        self.draft.blocks.swap(index, to as usize);
        cx.notify();
    }

    fn remove_block(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.draft.blocks.len() {
            self.draft.blocks.remove(index);
            cx.notify();
        }
    }

    fn set_required(&mut self, index: usize, on: bool, cx: &mut Context<Self>) {
        if let Some(c) = self
            .draft
            .blocks
            .get_mut(index)
            .and_then(|b| b.get_mut("component"))
        {
            with_required(c, on);
            cx.notify();
        }
    }

    fn add_choice(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let blocks = self.blocks_now(cx);
        self.draft.blocks = blocks;
        let Some(c) = self
            .draft
            .blocks
            .get_mut(index)
            .and_then(|b| b.get_mut("component"))
        else {
            return;
        };
        let kind = kind_of(c);
        let mut list = options(c);
        if list.len() >= max_options(kind) {
            return;
        }
        let n = list.len() + 1;
        list.push(
            json!({ "label": tf("Choice {0}", &[n.into()]), "value": format!("choice-{}", uid()) }),
        );
        if kind == "CheckboxGroup" {
            c["max_values"] = json!(list.len());
        }
        c["options"] = json!(list);
        let b = self.draft.blocks[index].clone();
        self.ensure_inputs(&b, window, cx);
        cx.notify();
    }

    fn remove_choice(&mut self, index: usize, value: &str, cx: &mut Context<Self>) {
        let blocks = self.blocks_now(cx);
        self.draft.blocks = blocks;
        let Some(c) = self
            .draft
            .blocks
            .get_mut(index)
            .and_then(|b| b.get_mut("component"))
        else {
            return;
        };
        let list: Vec<Value> = options(c)
            .into_iter()
            .filter(|o| s(o, "value") != value)
            .collect();
        if s(c, "type") == "CheckboxGroup" {
            let max = c.get("max_values").and_then(Value::as_u64).unwrap_or(1) as usize;
            c["max_values"] = json!(max.min(list.len()).max(1));
        }
        c["options"] = json!(list);
        cx.notify();
    }

    // -------------------------------------------------------- saving

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !have(self.state.read(cx), &self.server, bits::MANAGE_SERVER)
            || self.saving
            || !self.problems(cx).is_empty()
        {
            return;
        }
        let body = self.current(cx);
        let created = self.is_new();
        let path = if created {
            format!("{}/member_applications/forms", server_path(&self.server))
        } else {
            format!(
                "{}/member_applications/forms/{}",
                server_path(&self.server),
                seg(&self.form_id)
            )
        };
        let send = if created {
            body.clone()
        } else {
            changed_only(&body, self.base.as_ref().unwrap_or(&Value::Null))
        };
        self.saving = true;
        self.error = None;
        cx.notify();
        let _ = window;
        api_call(
            &self.state,
            cx,
            move |api| async move {
                if created {
                    api.post::<Value>(&path, &send).await
                } else {
                    api.patch::<Value>(&path, &send).await
                }
            },
            move |this: &mut Self, r, cx| {
                this.saving = false;
                match r {
                    Ok(kept) => {
                        this.base = Some(body);
                        let (st, sv) = (this.state.clone(), this.server.clone());
                        apps::server_forms(&st, &sv, true, cx);
                        let id = s(&kept, "_id").to_owned();
                        if created && !id.is_empty() {
                            // nothing is unsaved any more: the page moves to the form's address
                            this.form_id = id.clone();
                            navigate(&st, &sv, &format!("applications/{id}"), cx);
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn post_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel_channel.is_empty() || self.posting || self.is_new() {
            return;
        }
        let label = self.panel_label.read(cx).value().trim().to_owned();
        let mut body = json!({ "channel": self.panel_channel });
        if !label.is_empty() {
            body["label"] = json!(label);
        }
        let path = format!(
            "{}/member_applications/forms/{}/panel",
            server_path(&self.server),
            seg(&self.form_id)
        );
        self.posting = true;
        self.error = None;
        cx.notify();
        let handle = window.window_handle();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.post::<Value>(&path, &body).await },
            move |this: &mut Self, r, cx| {
                this.posting = false;
                match r {
                    Ok(_) => {
                        let (st, sv) = (this.state.clone(), this.server.clone());
                        apps::server_forms(&st, &sv, true, cx);
                        let _ = handle.update(cx, |_, w, cx| {
                            w.push_notification(
                                Notification::new()
                                    .message(t("The panel was posted.").into_owned()),
                                cx,
                            )
                        });
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn ask_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_new() {
            return;
        }
        let page = cx.entity().downgrade();
        layout::confirm(
            window,
            cx,
            t("Delete this form?").into_owned(),
            t("Its panel message and every application sent with it are deleted. This can't be undone.").into_owned(),
            t("Delete").into_owned(),
            true,
            move |_, w, cx| {
                w.close_dialog(cx);
                let _ = page.update(cx, |this, cx| this.remove(cx));
            },
        );
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        if self.is_new() {
            return;
        }
        let path = format!(
            "{}/member_applications/forms/{}",
            server_path(&self.server),
            seg(&self.form_id)
        );
        api_call(
            &self.state,
            cx,
            move |api| async move { api.delete(&path).await },
            |this: &mut Self, r, cx| match r {
                Ok(()) => {
                    let (st, sv) = (this.state.clone(), this.server.clone());
                    apps::server_forms(&st, &sv, true, cx);
                    navigate(&st, &sv, "applications", cx);
                }
                Err(e) => {
                    this.error = Some(e);
                    cx.notify();
                }
            },
        );
    }

    // -------------------------------------------------------- drawing

    fn question_card(
        &self,
        p: &Palette,
        index: usize,
        number: usize,
        block: &Value,
        can: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = cx.entity().downgrade();
        let count = self.draft.blocks.len();
        let tools = {
            let mut row_el = hrow().flex_none().gap(px(2.));
            for (key, icon, label, by) in [
                ("up", L::ArrowUp, t("Move up"), -1isize),
                ("down", L::ArrowDown, t("Move down"), 1),
            ] {
                let off = !can || (by < 0 && index == 0) || (by > 0 && index + 1 >= count);
                let pg = page.clone();
                let _ = label;
                row_el = row_el.child(
                    parts::toolbar_button(
                        p,
                        SharedString::from(format!("appform-{key}-{index}")),
                        icon,
                        16.,
                    )
                    .when(off, |d| d.opacity(0.4))
                    .when(!off, |d| {
                        d.on_click(move |_, _, cx| {
                            let _ = pg.update(cx, |this, cx| this.move_block(index, by, cx));
                        })
                    }),
                );
            }
            let pg = page.clone();
            row_el.child(
                parts::toolbar_button(
                    p,
                    SharedString::from(format!("appform-remove-{index}")),
                    L::Trash,
                    16.,
                )
                .when(!can, |d| d.opacity(0.4))
                .when(can, |d| {
                    d.on_click(move |_, _, cx| {
                        let _ = pg.update(cx, |this, cx| this.remove_block(index, cx));
                    })
                }),
            )
        };
        if s(block, "type") != "Field" {
            // words above the fields: kept as they are
            let words = s(block, "content").to_owned();
            return v_flex()
                .w_full()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(10.))
                .border_1()
                .border_color(parts::border_subtle())
                .child(
                    hrow()
                        .w_full()
                        .items_center()
                        .gap(px(8.))
                        .child(Icon::new(L::Type).size(px(16.)).text_color(p.accent))
                        .child(div().flex_1().min_w_0().child(layout::start(text(
                            t("Words above the fields").into_owned(),
                            13.,
                            18.,
                            FontWeight::SEMIBOLD,
                            p.fg_secondary,
                        ))))
                        .child(tools),
                )
                .child(layout::start(text(
                    if words.is_empty() {
                        t("Empty words").into_owned()
                    } else {
                        words
                    },
                    14.,
                    20.,
                    FontWeight::NORMAL,
                    p.fg_primary,
                )))
                .into_any_element();
        }
        let c = block.get("component").cloned().unwrap_or(Value::Null);
        let id = s(&c, "custom_id").to_owned();
        let kind = kind_of(&c);
        let required = is_required(&c);
        let head = hrow()
            .w_full()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_none()
                    .size(px(24.))
                    .rounded(px(6.))
                    .bg(p.accent.opacity(0.14))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(kind_icon(kind))
                            .size(px(14.))
                            .text_color(p.accent),
                    ),
            )
            .child(div().flex_1().min_w_0().child(layout::start(text(
                tf("Question {0}", &[number.into()]),
                13.,
                18.,
                FontWeight::SEMIBOLD,
                p.fg_secondary,
            ))))
            .child(tools);
        let mut card = v_flex()
            .w_full()
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(parts::border_subtle())
            .child(head);
        // the question and its kind
        let label_el: AnyElement = match self.labels.get(&id) {
            Some(input) => div().w_full().child(Input::of(input)).into_any_element(),
            None => div().into_any_element(),
        };
        let pg = page.clone();
        let set_kind = Rc::new(move |k: &'static str, w: &mut Window, cx: &mut App| {
            let _ = pg.update(cx, |this, cx| this.set_kind(index, k, w, cx));
        });
        let kinds = parts::select(
            p,
            SharedString::from(format!("appform-kind-{index}")),
            kind_label(kind),
            220.,
            move |mut menu, _, _| {
                for k in KINDS {
                    let f = set_kind.clone();
                    menu = menu.item(
                        PopupMenuItem::new(kind_label(k))
                            .checked(k == kind)
                            .on_click(move |_, w, cx| f(k, w, cx)),
                    );
                }
                menu
            },
        );
        card = card.child(
            hrow()
                .w_full()
                .items_end()
                .gap(px(12.))
                .flex_wrap()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(px(220.))
                        .gap(px(8.))
                        .child(layout::start(text(
                            t("Question").into_owned(),
                            13.,
                            20.,
                            FontWeight::SEMIBOLD,
                            p.fg_secondary,
                        )))
                        .child(label_el),
                )
                .child(
                    v_flex()
                        .flex_none()
                        .gap(px(8.))
                        .child(layout::start(text(
                            t("Kind of answer").into_owned(),
                            13.,
                            20.,
                            FontWeight::SEMIBOLD,
                            p.fg_secondary,
                        )))
                        .child(div().when(!can, |d| d.opacity(0.6)).child(kinds)),
                ),
        );
        // the choices
        if is_choice(kind) {
            let list = options(&c);
            let mut col = v_flex().w_full().gap(px(8.)).child(layout::start(text(
                t("Choices").into_owned(),
                13.,
                20.,
                FontWeight::SEMIBOLD,
                p.fg_secondary,
            )));
            for (i, o) in list.iter().enumerate() {
                let value = s(o, "value").to_owned();
                let key = format!("{id}#{value}");
                let pg = page.clone();
                let input_el: AnyElement = match self.choices.get(&key) {
                    Some(input) => div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::of(input))
                        .into_any_element(),
                    None => div().flex_1().into_any_element(),
                };
                let few = list.len() <= min_options(kind);
                col = col.child(
                    hrow()
                        .w_full()
                        .items_center()
                        .gap(px(8.))
                        .child(input_el)
                        .child(
                            parts::toolbar_button(
                                p,
                                SharedString::from(format!("appform-choice-remove-{index}-{i}")),
                                L::X,
                                16.,
                            )
                            .when(!can || few, |d| d.opacity(0.4))
                            .when(can && !few, |d| {
                                d.on_click(move |_, _, cx| {
                                    let _ = pg.update(cx, |this, cx| {
                                        this.remove_choice(index, &value, cx)
                                    });
                                })
                            }),
                        ),
                );
            }
            let full = list.len() >= max_options(kind);
            let pg = page.clone();
            col = col.child(
                hrow().child(
                    parts::button(
                        p,
                        SharedString::from(format!("appform-choice-add-{index}")),
                        "",
                        Variant::Text,
                    )
                    .h(px(32.))
                    .gap(px(6.))
                    .child(Icon::new(L::Plus).size(px(16.)))
                    .child(t("Add a choice").into_owned())
                    .when(!can || full, |d| d.opacity(0.5))
                    .when(can && !full, |d| {
                        d.on_click(move |_, w, cx| {
                            let _ = pg.update(cx, |this, cx| this.add_choice(index, w, cx));
                        })
                    }),
                ),
            );
            card = card.child(col);
        }
        // must be answered
        if kind != "Checkbox" {
            let pg = page.clone();
            card = card.child(
                hrow()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(layout::start(text(
                        t("Must be answered").into_owned(),
                        14.,
                        20.,
                        FontWeight::MEDIUM,
                        p.fg_primary,
                    )))
                    .child(div().when(!can, |d| d.opacity(0.6)).child(parts::toggle(
                        p,
                        SharedString::from(format!("appform-required-{index}")),
                        required,
                        move |on, _, cx| {
                            if can {
                                let _ = pg.update(cx, |this, cx| this.set_required(index, on, cx));
                            }
                        },
                    ))),
            );
        }
        card.into_any_element()
    }

    /// The form as people will see it (`Preview`).
    fn preview(&self, p: &Palette, cx: &App) -> AnyElement {
        let body = self.current(cx);
        let s_ = self.state.read(cx);
        let title = s(&body, "title");
        let mut col = v_flex()
            .w_full()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(16.))
            .border_1()
            .border_color(parts::card_border())
            .bg(layout::box_bg())
            .child(
                hrow()
                    .gap(px(6.))
                    .items_center()
                    .text_color(p.fg_secondary)
                    .child(Icon::new(L::Eye).size(px(16.)))
                    .child(text(
                        t("Preview").into_owned(),
                        12.,
                        16.,
                        FontWeight::BOLD,
                        p.fg_secondary,
                    )),
            )
            .child(layout::start(text(
                if title.is_empty() {
                    t("Untitled form").into_owned()
                } else {
                    title.to_owned()
                },
                16.,
                22.,
                FontWeight::SEMIBOLD,
                p.fg_primary,
            )));
        let description = s(&body, "description");
        if !description.is_empty() {
            col = col.child(layout::start(text(
                description.to_owned(),
                14.,
                20.,
                FontWeight::NORMAL,
                p.fg_secondary,
            )));
        }
        let rules = apps::rules(s_, &self.server, &body);
        if !rules.is_empty() {
            let mut list = v_flex().gap(px(2.));
            for r in rules {
                list = list.child(layout::start(text(
                    format!("• {r}"),
                    13.,
                    20.,
                    FontWeight::NORMAL,
                    p.fg_secondary,
                )));
            }
            col = col.child(list);
        }
        let questions = questions_of(&body["form"]);
        if questions.is_empty() {
            col = col.child(layout::start(text(
                t("The questions you add show here.").into_owned(),
                14.,
                20.,
                FontWeight::NORMAL,
                p.fg_secondary,
            )));
        } else {
            let mut list = v_flex().gap(px(8.));
            for q in questions {
                let c = q.get("component").cloned().unwrap_or(Value::Null);
                let label = s(q, "label");
                list = list.child(
                    hrow()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_none()
                                .size(px(24.))
                                .rounded(px(6.))
                                .bg(p.accent.opacity(0.14))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(kind_icon(kind_of(&c)))
                                        .size(px(14.))
                                        .text_color(p.accent),
                                ),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(14.))
                                .text_color(p.fg_primary)
                                .child(if label.is_empty() {
                                    t("Untitled question").into_owned()
                                } else {
                                    label.to_owned()
                                }),
                        )
                        .when(s(&c, "type") != "Checkbox" && is_required(&c), |d| {
                            d.child(
                                div()
                                    .text_color(p.error)
                                    .font_weight(FontWeight::BOLD)
                                    .child("*"),
                            )
                        }),
                );
            }
            col = col.child(list);
        }
        col.into_any_element()
    }
}

/// A plain text box (the `field` frame without a label).
struct Input;
impl Input {
    fn of(input: &Entity<InputState>) -> AnyElement {
        div()
            .w_full()
            .h(px(40.))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded(px(10.))
            .bg(gpui::rgb(0x1D1F31))
            .border_1()
            .border_color(parts::field_border())
            .text_size(px(14.))
            .child(
                gpui_component::input::Input::new(input)
                    .appearance(false)
                    .w_full(),
            )
            .into_any_element()
    }
}

impl Render for ApplicationFormPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let st = self.state.read(cx);
        let needs = missing(st, &self.server, Need::ManageServer);
        let can = have(st, &self.server, bits::MANAGE_SERVER);
        let gone = self.stored(cx).is_none();
        if gone {
            // still loading, or no longer there
            let loaded = self.store.read(cx).forms(&self.server).is_some();
            return page_stack()
                .when(loaded, |d| {
                    d.child(parts::note(
                        &p,
                        t("This form is not there any more.").into_owned(),
                    ))
                })
                .into_any_element();
        }
        let page = cx.entity().downgrade();
        let mut main = page_stack();
        if !can {
            main = main.child(layout::read_only_note(
                &p,
                t("Only people who can manage the server change forms.").into_owned(),
            ));
        }

        // Form: title, description, open
        let open = self.draft.open;
        let (p1, p2) = (page.clone(), page.clone());
        let form = parts::untitled()
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.))
                    .p(px(16.))
                    .child(field(
                        &p,
                        "appform-title",
                        Some(t("Title").into_owned().into()),
                        &self.title,
                        Some(MAX_TITLE),
                        window,
                        cx,
                    ))
                    .child(super::channel::textarea_field(
                        &p,
                        "appform-description",
                        t("Description").into_owned(),
                        &self.description,
                        MAX_DESCRIPTION,
                        window,
                        cx,
                    )),
            )
            .row(
                row("appform-open", t("Open for applications").into_owned())
                    .icon(L::LogIn)
                    .description(t("When closed, nobody can apply with this form.").into_owned())
                    .disabled(!can)
                    .on_click(move |_, cx| {
                        let _ = p1.update(cx, |this, cx| {
                            this.draft.open = !this.draft.open;
                            cx.notify();
                        });
                    })
                    .control(parts::toggle(
                        &p,
                        "appform-open-toggle",
                        open,
                        move |on, _, cx| {
                            let _ = p2.update(cx, |this, cx| {
                                this.draft.open = on;
                                cx.notify();
                            });
                        },
                    )),
            )
            .render(&p);
        main = main.child(anchor(
            &p,
            "form",
            Some(t("Form").into_owned().into()),
            None,
            needs,
            form,
        ));

        // Questions
        let mut qs = v_flex().w_full().gap(px(12.)).p(px(16.));
        let blocks = self.draft.blocks.clone();
        let mut number = 0;
        for (i, b) in blocks.iter().enumerate() {
            if s(b, "type") == "Field" {
                number += 1;
            }
            qs = qs.child(self.question_card(&p, i, number, b, can, cx));
        }
        let fields = self.field_ids().len();
        let max = self.question_max(cx);
        let full = fields >= max || blocks.len() >= MAX_FORM_BLOCKS;
        let pg = page.clone();
        let add = Rc::new(move |k: &'static str, w: &mut Window, cx: &mut App| {
            let _ = pg.update(cx, |this, cx| this.add(k, w, cx));
        });
        let add_menu = parts::select(
            &p,
            "appform-add",
            t("Add a question").into_owned(),
            220.,
            move |mut menu, _, _| {
                for k in KINDS {
                    let f = add.clone();
                    menu = menu.item(
                        PopupMenuItem::new(kind_label(k)).on_click(move |_, w, cx| f(k, w, cx)),
                    );
                }
                menu
            },
        );
        qs = qs.child(
            hrow()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(div().when(!can || full, |d| d.opacity(0.5)).child(add_menu))
                .child(text(
                    tf("{0} of {1} questions", &[fields.into(), max.into()]),
                    13.,
                    18.,
                    FontWeight::NORMAL,
                    p.fg_muted,
                )),
        );
        // the builder counts the questions; this only offers more
        // (`<Show when={questionLimit().raised}><LimitHint …>`)
        let qs = qs.children(super::wings_limit_hint(&self.state, &self.server, "application_questions", true, cx));
        main = main.child(anchor(
            &p,
            "questions",
            Some(
                t_ctx("server applications", "Questions")
                    .into_owned()
                    .into(),
            ),
            // the web's line ends "Drag to reorder.": here the arrows move questions
            None,
            None,
            parts::untitled().child(qs).render(&p),
        ));

        // When accepted, reviewers, who can apply
        let roles_hint = super::wings_limit_hint(&self.state, &self.server, "application_roles", false, cx);
        let s_ = self.state.read(cx);
        let rank = if is_owner(s_, &self.server) {
            None
        } else {
            Some(my_ranking(s_, &self.server))
        };
        let role_max = self.role_max(cx);
        let s_ = self.state.read(cx);
        let chips = |id: &str,
                     chosen: &[String],
                     max: Option<usize>,
                     rank: Option<i64>,
                     set: fn(&mut Draft, Vec<String>)| {
            let pg = page.clone();
            role_chips(
                &p,
                s_,
                id,
                &self.server,
                chosen,
                max,
                rank,
                !can,
                Rc::new(move |roles, _, cx| {
                    let _ = pg.update(cx, |this, cx| {
                        set(&mut this.draft, roles);
                        cx.notify();
                    });
                }),
            )
        };
        let accept = chips(
            "application-roles",
            &self.draft.roles_on_accept,
            role_max,
            rank,
            |d, r| d.roles_on_accept = r,
        );
        let reviewers = chips(
            "application-reviewers",
            &self.draft.reviewer_roles,
            None,
            None,
            |d, r| d.reviewer_roles = r,
        );
        let any = chips(
            "application-roles-any",
            &self.draft.roles_any,
            None,
            None,
            |d, r| d.roles_any = r,
        );
        main = main
            .child(anchor(
                &p,
                "accept",
                Some(t("When accepted").into_owned().into()),
                Some(t("These roles are given at once, and the applicant gets a message.").into_owned().into()),
                None,
                parts::untitled()
                    .child(v_flex().w_full().gap(px(8.)).p(px(16.)).child(accept).children(roles_hint))
                    .render(&p),
            ))
            .child(anchor(
                &p,
                "reviewers",
                Some(t("Reviewers of this form").into_owned().into()),
                Some(t("Besides the server's reviewers, members with these roles decide applications to this form.").into_owned().into()),
                None,
                parts::untitled().child(div().w_full().p(px(16.)).child(reviewers)).render(&p),
            ));
        let pair = |a: AnyElement, b: AnyElement| {
            hrow()
                .w_full()
                .gap(px(12.))
                .items_end()
                .child(div().flex_1().min_w_0().child(a))
                .child(div().flex_1().min_w_0().child(b))
        };
        let num = |id: &'static str, label: String, input: &Entity<InputState>| {
            field(&p, id, Some(label.into()), input, None, window, cx).into_any_element()
        };
        let who = v_flex()
            .w_full()
            .gap(px(16.))
            .p(px(16.))
            .child(pair(
                num(
                    "appform-age",
                    t("Account age in days (at least)").into_owned(),
                    &self.age,
                ),
                num(
                    "appform-member",
                    t("Days as a member (at least)").into_owned(),
                    &self.member,
                ),
            ))
            .child(pair(
                num(
                    "appform-cooldown",
                    t("Days before applying again after a refusal").into_owned(),
                    &self.cooldown,
                ),
                num(
                    "appform-pending",
                    t("Waiting applications at most").into_owned(),
                    &self.pending_max,
                ),
            ))
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(layout::start(text(
                        t("Only members with one of these roles (optional)").into_owned(),
                        12.,
                        16.,
                        FontWeight::BOLD,
                        p.fg_secondary,
                    )))
                    .child(any),
            );
        main = main.child(anchor(
            &p,
            "who",
            Some(t("Who can apply").into_owned().into()),
            Some(
                t("People who don't meet these see why before they start.")
                    .into_owned()
                    .into(),
            ),
            None,
            parts::untitled().child(who).render(&p),
        ));

        // Panel message and delete (saved forms only)
        if !self.is_new() {
            let s_ = self.state.read(cx);
            let channels = text_channels(s_, &self.server);
            let stored = self.stored(cx).unwrap_or(Value::Null);
            let posted_id = stored
                .get("panel")
                .and_then(|x| x.get("channel"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let posted_in = posted_id.as_ref().and_then(|id| {
                server_channels(s_, &self.server)
                    .into_iter()
                    .find(|c| &c.0 == id)
                    .map(|c| c.1)
            });
            let current = self.panel_channel.clone();
            let shown = channels
                .iter()
                .find(|c| c.0 == current)
                .map(|c| channel_label(&c.1, false))
                .unwrap_or_else(|| t("Choose a channel").into_owned());
            let pg = page.clone();
            let set_channel = Rc::new(move |v: String, cx: &mut App| {
                let _ = pg.update(cx, |this, cx| {
                    this.panel_channel = v;
                    cx.notify();
                });
            });
            let select = parts::select(
                &p,
                "appform-panel-channel",
                shown,
                240.,
                move |mut menu, _, _| {
                    let f = set_channel.clone();
                    menu = menu.item(
                        PopupMenuItem::new(t("Choose a channel").into_owned())
                            .checked(current.is_empty())
                            .on_click(move |_, _, cx| f(String::new(), cx)),
                    );
                    for (cid, name) in channels.clone() {
                        let f = set_channel.clone();
                        let checked = cid == current;
                        menu = menu.item(
                            PopupMenuItem::new(channel_label(&name, false))
                                .checked(checked)
                                .on_click(move |_, _, cx| f(cid.clone(), cx)),
                        );
                    }
                    menu
                },
            );
            let dirty = self.dirty(cx);
            let off = !can || self.panel_channel.is_empty() || self.posting || dirty;
            let post = parts::button(
                &p,
                "application-post-panel",
                if posted_id.is_some() {
                    t("Post again")
                } else {
                    t("Post panel")
                }
                .into_owned(),
                Variant::Tonal,
            )
            .h(px(32.))
            .when(off, |d| d.opacity(0.5))
            .when(!off, |d| {
                d.on_click(cx.listener(|this, _, w, cx| this.post_panel(w, cx)))
            });
            let state_line = hrow()
                .items_center()
                .gap(px(6.))
                .text_size(px(13.))
                .text_color(p.fg_secondary)
                .child(
                    Icon::new(if posted_in.is_some() {
                        L::CircleCheck
                    } else {
                        L::Info
                    })
                    .size(px(16.))
                    .text_color(if posted_in.is_some() {
                        layout::success()
                    } else {
                        p.fg_secondary
                    }),
                )
                .child(match &posted_in {
                    Some(name) => tf("Posted in #{0}", &[arg(apps::isolate(name))]),
                    None => t("Not posted yet").into_owned(),
                });
            let label_field = v_flex()
                .gap(px(8.))
                .child(layout::start(text(
                    t("Button label").into_owned(),
                    12.,
                    16.,
                    FontWeight::BOLD,
                    p.fg_secondary,
                )))
                .child(Input::of(&self.panel_label));
            let channel_field = v_flex()
                .gap(px(8.))
                .child(layout::start(text(
                    t("Channel").into_owned(),
                    12.,
                    16.,
                    FontWeight::BOLD,
                    p.fg_secondary,
                )))
                .child(div().when(!can, |d| d.opacity(0.6)).child(select));
            let panel = v_flex()
                .w_full()
                .gap(px(16.))
                .p(px(16.))
                .child(pair(
                    channel_field.into_any_element(),
                    label_field.into_any_element(),
                ))
                .child(
                    hrow()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .pt(px(12.))
                        .border_t_1()
                        .border_color(parts::border_subtle())
                        .child(state_line)
                        .child(post),
                );
            main = main.child(anchor(
                &p,
                "panel",
                Some(t("Panel message").into_owned().into()),
                Some(t("A message with the form's title, description and an Apply button. Posting it again moves it to the channel chosen.").into_owned().into()),
                None,
                parts::untitled().child(panel).render(&p),
            ));
            let pg = page.clone();
            let delete = parts::untitled()
                .row(
                    row("appform-delete", t("Delete form").into_owned())
                        .icon(L::Trash)
                        .danger(true)
                        .disabled(!can)
                        .description(
                            t("Its panel message and every application sent with it are deleted.")
                                .into_owned(),
                        )
                        .on_click(move |w, cx| {
                            let _ = pg.update(cx, |this, cx| this.ask_delete(w, cx));
                        }),
                )
                .render(&p);
            main = main.child(anchor(
                &p,
                "delete",
                Some(t("Delete this form").into_owned().into()),
                None,
                None,
                delete,
            ));
        }

        // what stops saving
        let problems = self.problems(cx);
        let dirty = self.dirty(cx);
        if !problems.is_empty() && (dirty || self.is_new()) {
            let mut list = v_flex().gap(px(4.));
            for pr in &problems {
                list = list.child(
                    hrow()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(13.))
                        .text_color(p.warning)
                        .child(Icon::new(L::CircleAlert).size(px(16.)))
                        .child(pr.clone()),
                );
            }
            main = main.child(list);
        }
        if let Some(e) = self.error.clone() {
            main = main.child(parts::note(&p, e));
        }

        let preview = self.preview(&p, cx);
        let (p5, p6) = (page.clone(), page);
        let bar = SaveBar::new(can && dirty)
            .saving(self.saving)
            .error(self.error.clone())
            .can_save(problems.is_empty())
            .render(
                &p,
                "appform",
                move |w, cx| {
                    let _ = p5.update(cx, |this, cx| this.reset(w, cx));
                },
                move |w, cx| {
                    let _ = p6.update(cx, |this, cx| this.save(w, cx));
                },
            );
        v_flex()
            .w_full()
            .gap(px(24.))
            .child(with_aside(main, preview, true))
            .children(bar)
            .into_any_element()
    }
}
