//! What the tickets page edits, and the rules the server checks, ported
//! from the web's `TicketsSettings.tsx` (`draftOf`, `send`), `tickets/api.ts`
//! (`RawTickets`), `tickets/design.ts` (`clean`, `problems`, the menus),
//! `tickets/form.ts` (`formProblems`, `cleanForm`, `fieldOf`) and
//! `tickets/templates.ts` (the starting designs).

use serde_json::{Map, Value, json};
use zrzur_i18n::t;

use crate::ui::tf;

/// A kind of ticket (`DraftType`).
#[derive(Clone, Debug, PartialEq)]
pub struct DraftType {
    pub id: String,
    pub name: String,
    pub staff_roles: Vec<String>,
    pub emoji: String,
    pub description: String,
    /// Its own first message; none: the server's
    pub welcome: Option<Value>,
    /// Its own category; empty: the server's
    pub category: String,
    /// Its own form; none: the server's
    pub form: Option<Value>,
}

/// `Draft`: everything the page's save bar saves.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub category: String,
    pub staff_roles: Vec<String>,
    pub message: String,
    pub label: String,
    pub types: Vec<DraftType>,
    pub welcome: Option<Value>,
    pub name_format: String,
    pub max_open: i64,
    pub per_hour: i64,
    pub open_roles: Vec<String>,
    pub closed_category: String,
    pub log_channel: String,
    pub staff_close_only: bool,
    pub no_rating: bool,
    pub form: Option<Value>,
    pub closed: Option<Value>,
    pub reminder: Option<Value>,
    pub answers: Option<Value>,
    pub reopened: Option<Value>,
    pub claimed: Option<Value>,
    pub deleted: Option<Value>,
    pub bot: String,
}

/// The designed messages besides the first one (`WelcomeEditor` `Message`).
pub const MESSAGES: [&str; 7] = [
    "welcome", "answers", "reminder", "claimed", "closed", "reopened", "deleted",
];

impl Draft {
    /// The design of one message (`welcome` of every ticket).
    pub fn design(&self, message: &str) -> Option<&Value> {
        match message {
            "welcome" => self.welcome.as_ref(),
            "answers" => self.answers.as_ref(),
            "reminder" => self.reminder.as_ref(),
            "claimed" => self.claimed.as_ref(),
            "closed" => self.closed.as_ref(),
            "reopened" => self.reopened.as_ref(),
            "deleted" => self.deleted.as_ref(),
            _ => None,
        }
    }

    pub fn design_mut(&mut self, message: &str) -> Option<&mut Option<Value>> {
        Some(match message {
            "welcome" => &mut self.welcome,
            "answers" => &mut self.answers,
            "reminder" => &mut self.reminder,
            "claimed" => &mut self.claimed,
            "closed" => &mut self.closed,
            "reopened" => &mut self.reopened,
            "deleted" => &mut self.deleted,
            _ => return None,
        })
    }
}

fn s(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn list(v: &Value, k: &str) -> Vec<String> {
    v.get(k)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// A design that is there and not empty.
fn blocks(v: &Value, k: &str) -> Option<Value> {
    v.get(k)
        .filter(|x| x.as_array().is_some_and(|a| !a.is_empty()))
        .cloned()
}

/// `draftOf`: what is saved, from the API's own answer.
pub fn draft_of(raw: &Value) -> Draft {
    let n = |k: &str, d: i64| {
        raw.get(k)
            .and_then(Value::as_i64)
            .filter(|x| *x != 0)
            .unwrap_or(d)
    };
    let b = |k: &str| raw.get(k).and_then(Value::as_bool).unwrap_or(false);
    Draft {
        category: s(raw, "category"),
        staff_roles: list(raw, "staff_roles"),
        message: s(raw, "message"),
        label: s(raw, "label"),
        types: raw
            .get("types")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|k| DraftType {
                        id: s(k, "id"),
                        name: s(k, "name"),
                        staff_roles: list(k, "staff_roles"),
                        emoji: s(k, "emoji"),
                        description: s(k, "description"),
                        welcome: blocks(k, "welcome"),
                        category: s(k, "category"),
                        form: k.get("form").filter(|f| f.is_object()).cloned(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        welcome: blocks(raw, "welcome"),
        name_format: s(raw, "name_format"),
        max_open: n("max_open", 1),
        per_hour: n("per_hour", 3),
        open_roles: list(raw, "open_roles"),
        closed_category: s(raw, "closed_category"),
        log_channel: s(raw, "log_channel"),
        staff_close_only: b("staff_close_only"),
        no_rating: b("no_rating"),
        form: raw.get("form").filter(|f| f.is_object()).cloned(),
        closed: blocks(raw, "closed"),
        reminder: blocks(raw, "reminder"),
        answers: blocks(raw, "answers"),
        reopened: blocks(raw, "reopened"),
        claimed: blocks(raw, "claimed"),
        deleted: blocks(raw, "deleted"),
        bot: s(raw, "bot"),
    }
}

/// `send()`'s body: the draft as the server keeps it.
pub fn body_of(enabled: bool, d: &Draft, rooms: &[String]) -> Value {
    let mut o = Map::new();
    o.insert("enabled".into(), enabled.into());
    if !rooms.is_empty() {
        o.insert("rooms".into(), json!(rooms));
    }
    if !d.name_format.trim().is_empty() {
        o.insert("name_format".into(), d.name_format.trim().into());
    }
    o.insert("max_open".into(), d.max_open.into());
    o.insert("per_hour".into(), d.per_hour.into());
    o.insert("open_roles".into(), json!(d.open_roles));
    if !d.closed_category.is_empty() {
        o.insert("closed_category".into(), d.closed_category.clone().into());
    }
    if !d.log_channel.is_empty() {
        o.insert("log_channel".into(), d.log_channel.clone().into());
    }
    o.insert("staff_close_only".into(), d.staff_close_only.into());
    o.insert("no_rating".into(), d.no_rating.into());
    if !d.category.is_empty() {
        o.insert("category".into(), d.category.clone().into());
    }
    o.insert("staff_roles".into(), json!(d.staff_roles));
    if !d.message.trim().is_empty() {
        o.insert("message".into(), d.message.trim().into());
    }
    if !d.label.trim().is_empty() {
        o.insert("label".into(), d.label.trim().into());
    }
    let types: Vec<Value> = d
        .types
        .iter()
        .map(|k| {
            let mut t = Map::new();
            t.insert("id".into(), k.id.clone().into());
            t.insert("name".into(), k.name.trim().into());
            t.insert("staff_roles".into(), json!(k.staff_roles));
            if !k.emoji.trim().is_empty() {
                t.insert("emoji".into(), k.emoji.trim().into());
            }
            if !k.description.trim().is_empty() {
                t.insert("description".into(), k.description.trim().into());
            }
            if let Some(w) = k.welcome.as_ref().filter(|w| non_empty(w)) {
                t.insert("welcome".into(), clean(w));
            }
            if !k.category.is_empty() {
                t.insert("category".into(), k.category.clone().into());
            }
            if let Some(f) = &k.form {
                t.insert("form".into(), clean_form(f));
            }
            Value::Object(t)
        })
        .collect();
    o.insert("types".into(), Value::Array(types));
    for (key, v) in [
        ("welcome", &d.welcome),
        ("closed", &d.closed),
        ("reminder", &d.reminder),
        ("answers", &d.answers),
        ("reopened", &d.reopened),
        ("claimed", &d.claimed),
        ("deleted", &d.deleted),
    ] {
        if let Some(v) = v.as_ref().filter(|v| non_empty(v)) {
            o.insert(key.into(), clean(v));
        }
    }
    if let Some(f) = &d.form {
        o.insert("form".into(), clean_form(f));
    }
    if !d.bot.is_empty() {
        o.insert("bot".into(), d.bot.clone().into());
    }
    Value::Object(o)
}

fn non_empty(v: &Value) -> bool {
    v.as_array().is_some_and(|a| !a.is_empty())
}

/// Drops `undefined`, `null` and `""` from an object.
fn strip(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(_, x)| !(x.is_null() || x.as_str() == Some("")))
                .map(|(k, x)| (k.clone(), x.clone()))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn clean_component(c: &Value) -> Value {
    if c["type"] == "StringSelect" {
        let mut out = c.clone();
        if let Some(opts) = c["options"].as_array() {
            out["options"] = Value::Array(opts.iter().map(strip).collect());
        }
        strip(&out)
    } else {
        strip(c)
    }
}

/// `clean`: a design without what the server does not keep.
pub fn clean(blocks: &Value) -> Value {
    let Some(list) = blocks.as_array() else {
        return json!([]);
    };
    Value::Array(
        list.iter()
            .map(|b| match b["type"].as_str() {
                Some("ActionRow") => {
                    let mut o = b.clone();
                    o["components"] = Value::Array(
                        b["components"]
                            .as_array()
                            .map(|a| a.iter().map(clean_component).collect())
                            .unwrap_or_default(),
                    );
                    o
                }
                Some("Section") => {
                    let mut o = b.clone();
                    o["text"] = Value::Array(
                        b["text"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter(|x| x.as_str().is_some_and(|s| !s.trim().is_empty()))
                                    .cloned()
                                    .collect()
                            })
                            .unwrap_or_default(),
                    );
                    o["button"] = if b["button"].is_object() {
                        clean_component(&b["button"])
                    } else {
                        Value::Null
                    };
                    o["thumbnail"] = if b["thumbnail"]["url"]
                        .as_str()
                        .is_some_and(|u| !u.trim().is_empty())
                    {
                        strip(&b["thumbnail"])
                    } else {
                        Value::Null
                    };
                    strip(&o)
                }
                Some("Gallery") => {
                    let mut o = b.clone();
                    o["items"] = Value::Array(
                        b["items"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter(|i| {
                                        i["url"].as_str().is_some_and(|u| !u.trim().is_empty())
                                    })
                                    .map(strip)
                                    .collect()
                            })
                            .unwrap_or_default(),
                    );
                    o
                }
                Some("Container") => {
                    let mut o = b.clone();
                    o["components"] = clean(&b["components"]);
                    strip(&o)
                }
                _ => b.clone(),
            })
            .collect(),
    )
}

// ---------------------------------------------------------------- forms

pub const MAX_FIELDS: usize = 5;
pub const MAX_BLOCKS: usize = 10;
pub const MAX_OPTIONS: usize = 25;
const MAX_GROUP_OPTIONS: usize = 10;

/// `FieldKind`: the kinds of question a form offers.
pub const FIELD_KINDS: [&str; 10] = [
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

pub fn kind_of(c: &Value) -> &'static str {
    match c["type"].as_str().unwrap_or_default() {
        "TextInput" => {
            if c["style"] == "Paragraph" {
                "Paragraph"
            } else {
                "Short"
            }
        }
        other => FIELD_KINDS
            .iter()
            .find(|k| **k == other)
            .copied()
            .unwrap_or("Short"),
    }
}

pub fn has_options(kind: &str) -> bool {
    matches!(kind, "StringSelect" | "RadioGroup" | "CheckboxGroup")
}

pub fn max_options(kind: &str) -> usize {
    if matches!(kind, "RadioGroup" | "CheckboxGroup") {
        MAX_GROUP_OPTIONS
    } else {
        MAX_OPTIONS
    }
}

fn min_options(kind: &str) -> usize {
    if kind == "RadioGroup" { 2 } else { 1 }
}

pub fn uid() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}", (n ^ (n >> 17)) & 0xFF_FFFF)
}

/// `newId` for a kind: time and a little chance, in base 36.
pub fn new_kind_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut v = (n / 1_000_000) as u64;
    let mut out = String::new();
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    while v > 0 {
        out.insert(0, DIGITS[(v % 36) as usize] as char);
        v /= 36;
    }
    let mut r = (n % 2_176_782_336) as u64;
    for _ in 0..6 {
        out.push(DIGITS[(r % 36) as usize] as char);
        r /= 36;
    }
    out
}

/// `fieldOf`: a field of this kind, keeping what can be kept of the one before.
pub fn field_of(kind: &str, before: Option<&Value>) -> Value {
    let custom_id = before
        .and_then(|b| b["custom_id"].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("field-{}", uid()));
    let kept: Vec<Value> = before
        .and_then(|b| b["options"].as_array())
        .map(|a| a.iter().take(MAX_GROUP_OPTIONS).cloned().collect())
        .unwrap_or_default();
    let choices = if kept.is_empty() {
        json!([{ "label": t("First choice"), "value": "first" }, { "label": t("Second choice"), "value": "second" }])
    } else {
        Value::Array(kept)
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
            let n = choices.as_array().map(Vec::len).unwrap_or(0);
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
pub fn is_required(c: &Value) -> bool {
    match c["type"].as_str().unwrap_or_default() {
        "TextInput" | "RadioGroup" | "CheckboxGroup" | "FileUpload" => {
            c["required"].as_bool().unwrap_or(true)
        }
        "Checkbox" => false,
        _ => c
            .get("min_values")
            .is_some_and(|m| m.as_i64().unwrap_or(1) > 0),
    }
}

/// `withRequired`
pub fn with_required(c: &Value, required: bool) -> Value {
    let mut o = c.clone();
    match c["type"].as_str().unwrap_or_default() {
        "TextInput" | "RadioGroup" | "CheckboxGroup" => o["required"] = required.into(),
        "Checkbox" => {}
        "FileUpload" => {
            o["required"] = required.into();
            o["min_values"] = (if required {
                c["min_values"].as_i64().unwrap_or(1).max(1)
            } else {
                0
            })
            .into();
        }
        _ => {
            o["min_values"] = (if required {
                c["min_values"].as_i64().unwrap_or(1).max(1)
            } else {
                0
            })
            .into()
        }
    }
    o
}

/// The field's least and most fit together, as the server checks them.
fn in_range(c: &Value) -> bool {
    let n = |k: &str| c.get(k).and_then(Value::as_i64);
    let offered = c["options"].as_array().map(Vec::len).unwrap_or(0) as i64;
    match c["type"].as_str().unwrap_or_default() {
        "TextInput" => {
            let max = n("max_length").unwrap_or(4000);
            let min = n("min_length").unwrap_or(0);
            (1..=4000).contains(&max) && min <= max
        }
        "FileUpload" => {
            let max = n("max_values").unwrap_or(1);
            let req = c["required"].as_bool() != Some(false);
            let min = n("min_values").unwrap_or(if req { 1 } else { 0 });
            (1..=10).contains(&max) && min <= max && !(req && min == 0)
        }
        "CheckboxGroup" => {
            let req = c["required"].as_bool() != Some(false);
            let min = n("min_values").unwrap_or(if req { 1 } else { 0 });
            let max = n("max_values").unwrap_or(offered);
            max >= 1 && min <= max && max <= offered && !(req && min == 0)
        }
        ty if c.get("min_values").is_some()
            || c.get("max_values").is_some()
            || ty == "StringSelect" =>
        {
            let min = n("min_values").unwrap_or(1);
            let max = n("max_values").unwrap_or(1);
            let offered = if ty == "StringSelect" { offered } else { 25 };
            max >= 1 && min <= max && max <= offered
        }
        _ => true,
    }
}

/// `formProblems`: what stops the form from being saved, in plain words.
pub fn form_problems(form: &Value) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut add = |s: String| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    let blocks = form["components"].as_array().cloned().unwrap_or_default();
    let fields: Vec<&Value> = blocks.iter().filter(|b| b["type"] == "Field").collect();
    if form["title"].as_str().unwrap_or_default().trim().is_empty() {
        add(t("The form needs a title.").into_owned());
    }
    if fields.is_empty() {
        add(t("Add at least one field.").into_owned());
    }
    for f in fields {
        if f["label"].as_str().unwrap_or_default().trim().is_empty() {
            add(t("Every field needs a question.").into_owned());
        }
        let c = &f["component"];
        let kind = kind_of(c);
        if has_options(kind) {
            let opts = c["options"].as_array().cloned().unwrap_or_default();
            let mut values: Vec<&str> = opts
                .iter()
                .map(|o| o["value"].as_str().unwrap_or_default())
                .collect();
            let bad = opts.is_empty()
                || opts.iter().any(|o| {
                    o["label"].as_str().unwrap_or_default().trim().is_empty()
                        || o["value"].as_str().unwrap_or_default().trim().is_empty()
                })
                || {
                    values.sort();
                    values.dedup();
                    values.len() != opts.len()
                }
                || opts.len() < min_options(kind)
                || opts.len() > max_options(kind);
            if bad {
                add(t("Every choice needs words and a value of its own.").into_owned());
            }
        }
        if !in_range(c) {
            add(
                t("A field asks for more than it offers, or its least is above its most.")
                    .into_owned(),
            );
        }
    }
    out
}

/// `cleanForm`: a form without empty words, as the server keeps it.
pub fn clean_form(form: &Value) -> Value {
    let components: Vec<Value> = form["components"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|b| b["type"] != "Text" || b["content"].as_str().is_some_and(|c| !c.trim().is_empty()))
        .map(|b| {
            if b["type"] == "Text" {
                return json!({ "type": "Text", "content": b["content"].as_str().unwrap_or_default().trim() });
            }
            if b["type"] != "Field" {
                return b;
            }
            let component = strip(&b["component"]);
            let mut o = Map::new();
            o.insert("type".into(), "Field".into());
            o.insert("label".into(), b["label"].as_str().unwrap_or_default().trim().into());
            if let Some(d) = b["description"].as_str().map(str::trim).filter(|d| !d.is_empty()) {
                o.insert("description".into(), d.into());
            }
            o.insert("component".into(), component);
            Value::Object(o)
        })
        .collect();
    json!({ "custom_id": "zt:form", "title": form["title"].as_str().unwrap_or_default().trim(), "components": components })
}

/// The form a switch starts with: one long answer.
pub fn starter_form(title: &str) -> Value {
    json!({
        "custom_id": "zt:form",
        "title": title,
        "components": [{
            "type": "Field",
            "label": t("What do you need?"),
            "component": { "type": "TextInput", "custom_id": "need", "style": "Paragraph", "label": "", "required": true, "max_length": 1000 },
        }],
    })
}

/// `sampleName`: a ticket channel's name as the server makes it.
pub fn sample_name(format: &str, kind: &str, user: &str) -> String {
    if format.trim().is_empty() {
        return "ticket-0042".into();
    }
    let name: String = format
        .replace("{number}", "0042")
        .replace("{user}", user)
        .replace("{kind}", kind)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase()
        .chars()
        .take(32)
        .collect();
    if name.replace('-', "").is_empty() {
        "ticket-0042".into()
    } else {
        name
    }
}

// ---------------------------------------------------------------- designs

/// A kind as a panel offers it (`Kind`).
#[derive(Clone, Debug)]
pub struct Kind {
    pub id: String,
    pub name: String,
    pub emoji: Option<String>,
    pub description: Option<String>,
}

const ACCENT: &str = "#E0195F";

/// `kindsMenu`: one option per kind of ticket.
fn kinds_menu(kinds: &[Kind], placeholder: &str) -> Value {
    let options: Vec<Value> = kinds
        .iter()
        .take(25)
        .map(|k| {
            let mut o = json!({ "label": k.name, "value": k.id });
            if let Some(e) = &k.emoji {
                o["emoji"] = e.clone().into();
            }
            if let Some(d) = &k.description {
                o["description"] = d.clone().into();
            }
            o
        })
        .collect();
    json!({ "type": "StringSelect", "custom_id": "zt:open", "placeholder": placeholder, "options": options })
}

const ACTION_EMOJI: [(&str, &str); 6] = [
    ("claim", "🙋"),
    ("transcript", "📄"),
    ("close", "🔒"),
    ("remind", "⏰"),
    ("reopen", "🔓"),
    ("delete", "🗑️"),
];

fn actions_menu(placeholder: &str, labels: &[(&str, String)]) -> Value {
    let options: Vec<Value> = labels
        .iter()
        .filter(|(_, l)| !l.is_empty())
        .map(|(a, l)| json!({ "label": l, "value": a, "emoji": ACTION_EMOJI.iter().find(|(x, _)| x == a).map(|(_, e)| *e).unwrap_or("") }))
        .collect();
    json!({ "type": "StringSelect", "custom_id": "zt:actions", "placeholder": placeholder, "options": options })
}

fn button(style: &str, label: &str, emoji: Option<&str>, id: &str) -> Value {
    let mut b = json!({ "type": "Button", "style": style, "label": label, "custom_id": id });
    if let Some(e) = emoji {
        b["emoji"] = e.into();
    }
    b
}

/// One starting design (`Template`).
pub struct Template {
    pub id: &'static str,
    pub name: String,
    pub blocks: Value,
}

/// `templates(place, kinds, words, names)`: the starting points of a
/// design in this place, with the web's own words.
pub fn templates(place: &str, kinds: &[Kind]) -> Vec<Template> {
    let card_n = t("Card").into_owned();
    let buttons_n = t("Card with buttons").into_owned();
    let menu_n = t("Card with a menu").into_owned();
    let plain_n = t("Plain").into_owned();
    let desk_n = t("Help desk").into_owned();
    let close = t("Close").into_owned();
    let claim = t("Take ticket").into_owned();
    let transcript = t("Save the conversation").into_owned();
    let actions_pick = t("Ticket actions").into_owned();
    match place {
        "panel" => {
            let title = t("Need help?").into_owned();
            let body =
                t("Choose what it is about and a private channel opens between you and our team.")
                    .into_owned();
            let pick = t("What is it about?").into_owned();
            let open = t("Open a ticket").into_owned();
            let desk_title = tf("{0} support", &["{server.name}".into()]);
            let footer = t("Only you and the team see your ticket.").into_owned();
            let open_buttons = || {
                let comps: Vec<Value> = if kinds.is_empty() {
                    vec![button("Primary", &open, None, "zt:open")]
                } else {
                    kinds
                        .iter()
                        .take(5)
                        .enumerate()
                        .map(|(i, k)| {
                            button(
                                if i == 0 { "Primary" } else { "Secondary" },
                                &k.name,
                                k.emoji.as_deref(),
                                &format!("zt:open:{}", k.id),
                            )
                        })
                        .collect()
                };
                json!({ "type": "ActionRow", "components": comps })
            };
            let kind_lines = kinds
                .iter()
                .take(10)
                .map(|k| {
                    format!(
                        "{}**{}**{}",
                        k.emoji
                            .as_ref()
                            .map(|e| format!("{e} "))
                            .unwrap_or_else(|| "• ".into()),
                        k.name,
                        k.description
                            .as_ref()
                            .map(|d| format!(" — {d}"))
                            .unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            let opener = || {
                if kinds.is_empty() {
                    open_buttons()
                } else {
                    json!({ "type": "ActionRow", "components": [kinds_menu(kinds, &pick)] })
                }
            };
            let mut desk = vec![
                json!({ "type": "Text", "content": format!("## 🎫 {desk_title}") }),
                json!({ "type": "Text", "content": body }),
            ];
            if !kind_lines.is_empty() {
                desk.push(json!({ "type": "Separator", "divider": true, "spacing": "Small" }));
                desk.push(json!({ "type": "Text", "content": kind_lines }));
            }
            desk.push(json!({ "type": "Separator", "divider": true, "spacing": "Large" }));
            desk.push(opener());
            desk.push(json!({ "type": "Text", "content": format!("*{footer}*") }));
            vec![
                Template {
                    id: "desk",
                    name: desk_n,
                    blocks: json!([{ "type": "Container", "accent": ACCENT, "components": desk }]),
                },
                Template {
                    id: "menu",
                    name: menu_n,
                    blocks: json!([{ "type": "Container", "accent": ACCENT, "components": [
                        { "type": "Text", "content": format!("## {title}") },
                        { "type": "Text", "content": body },
                        { "type": "Separator", "divider": true },
                        opener(),
                    ]}]),
                },
                Template {
                    id: "buttons",
                    name: buttons_n,
                    blocks: json!([{ "type": "Container", "accent": ACCENT, "components": [
                        { "type": "Text", "content": format!("## {title}") },
                        { "type": "Text", "content": body },
                        open_buttons(),
                    ]}]),
                },
                Template {
                    id: "plain",
                    name: plain_n,
                    blocks: json!([
                        { "type": "Text", "content": format!("**{title}**\n{body}") },
                        { "type": "ActionRow", "components": [button("Primary", &open, Some("🎫"), "zt:open")] },
                    ]),
                },
            ]
        }
        "reminder" => {
            let body = tf(
                "{0}, the team is waiting for your answer.",
                &["{user}".into()],
            );
            vec![
                Template {
                    id: "card",
                    name: desk_n,
                    blocks: json!([{ "type": "Container", "accent": "#F0B232", "components": [
                        { "type": "Text", "content": format!("### ⏰ {body}") },
                        { "type": "ActionRow", "components": [button("Danger", &close, Some("🔒"), "zt:close")] },
                    ]}]),
                },
                Template {
                    id: "plain",
                    name: plain_n,
                    blocks: json!([{ "type": "Text", "content": format!("⏰ {body}") }]),
                },
            ]
        }
        "reopened" | "claimed" | "deleted" => {
            let (emoji, accent, body) = match place {
                "reopened" => (
                    "🔓",
                    "#23A55A",
                    tf("{0} opened this ticket again.", &["{staff}".into()]),
                ),
                "claimed" => (
                    "🙋",
                    "#5865F2",
                    tf(
                        "{0} took this ticket and will help you.",
                        &["{staff}".into()],
                    ),
                ),
                _ => (
                    "🗑️",
                    "#DA373C",
                    tf(
                        "Ticket {0} of {1} was deleted by {2}.",
                        &["{ticket.number}".into(), "{user}".into(), "{staff}".into()],
                    ),
                ),
            };
            vec![
                Template {
                    id: "card",
                    name: desk_n,
                    blocks: json!([{ "type": "Container", "accent": accent, "components": [{ "type": "Text", "content": format!("{emoji} {body}") }] }]),
                },
                Template {
                    id: "plain",
                    name: plain_n,
                    blocks: json!([{ "type": "Text", "content": format!("{emoji} {body}") }]),
                },
            ]
        }
        "closed" => {
            let reopen = t("Reopen").into_owned();
            let delete = t("Delete").into_owned();
            let closed_title = t("Ticket closed").into_owned();
            let closed_by = tf("Closed by {0}", &["{closer}".into()]);
            vec![
                Template {
                    id: "card",
                    name: desk_n,
                    blocks: json!([{ "type": "Container", "accent": "#5865F2", "components": [
                        { "type": "Text", "content": format!("### 🔒 {closed_title}") },
                        { "type": "Text", "content": format!("-# {closed_by}") },
                        { "type": "Separator", "divider": true, "spacing": "Small" },
                        { "type": "ActionRow", "components": [
                            button("Success", &reopen, Some("🔓"), "zt:reopen"),
                            button("Secondary", &transcript, Some("📄"), "zt:transcript"),
                            button("Danger", &delete, Some("🗑️"), "zt:delete"),
                        ]},
                    ]}]),
                },
                Template {
                    id: "menu",
                    name: menu_n,
                    blocks: json!([
                        { "type": "Text", "content": format!("🔒 {closed_by}") },
                        { "type": "ActionRow", "components": [actions_menu(&actions_pick, &[("reopen", reopen.clone()), ("transcript", transcript.clone()), ("delete", delete.clone())])] },
                    ]),
                },
            ]
        }
        "answers" => vec![
            Template {
                id: "card",
                name: desk_n,
                blocks: json!([{ "type": "Container", "accent": ACCENT, "components": [
                    { "type": "Text", "content": "### 📝 {form.title}" },
                    { "type": "Separator", "divider": true, "spacing": "Small" },
                    { "type": "Text", "content": "{answers}" },
                ]}]),
            },
            Template {
                id: "plain",
                name: plain_n,
                blocks: json!([{ "type": "Text", "content": "{answers}" }]),
            },
        ],
        // the first message of a ticket
        _ => {
            let welcome_title = tf("Ticket {0}", &["{ticket.number}".into()]);
            let welcome_body = tf(
                "Welcome {0}! Tell us what you need and the team will answer here.",
                &["{user}".into()],
            );
            let opened_by = tf("Opened by {0}", &["{user}".into()]);
            let remind = t("Remind").into_owned();
            vec![
                Template {
                    id: "desk",
                    name: desk_n,
                    blocks: json!([{ "type": "Container", "accent": ACCENT, "components": [
                        { "type": "Text", "content": format!("## 🎫 {welcome_title}") },
                        { "type": "Text", "content": format!("*{opened_by}*") },
                        { "type": "Separator", "divider": true, "spacing": "Small" },
                        { "type": "Text", "content": welcome_body },
                        { "type": "Separator", "divider": true, "spacing": "Large" },
                        { "type": "ActionRow", "components": [
                            button("Danger", &close, Some("🔒"), "zt:close"),
                            button("Primary", &claim, Some("🙋"), "zt:claim"),
                            button("Secondary", &transcript, Some("📄"), "zt:transcript"),
                        ]},
                    ]}]),
                },
                Template {
                    id: "card",
                    name: card_n,
                    blocks: json!([{ "type": "Container", "accent": ACCENT, "components": [
                        { "type": "Text", "content": format!("## {welcome_title}") },
                        { "type": "Text", "content": welcome_body },
                        { "type": "Separator", "divider": true },
                        { "type": "ActionRow", "components": [
                            button("Danger", &close, Some("🔒"), "zt:close"),
                            button("Secondary", &claim, Some("🙋"), "zt:claim"),
                        ]},
                    ]}]),
                },
                Template {
                    id: "menu",
                    name: menu_n,
                    blocks: json!([{ "type": "Container", "accent": ACCENT, "components": [
                        { "type": "Text", "content": format!("## {welcome_title}") },
                        { "type": "Text", "content": welcome_body },
                        { "type": "ActionRow", "components": [actions_menu(&actions_pick, &[
                            ("remind", remind), ("close", close.clone()), ("claim", claim.clone()), ("transcript", transcript.clone()),
                        ])] },
                    ]}]),
                },
                Template {
                    id: "plain",
                    name: plain_n,
                    blocks: json!([
                        { "type": "Text", "content": welcome_body },
                        { "type": "ActionRow", "components": [{ "type": "Button", "style": "Danger", "label": close, "custom_id": "zt:close" }] },
                    ]),
                },
            ]
        }
    }
}

/// The place a message's design goes (`WelcomeEditor` `place()`).
pub fn place_of(message: &str) -> &'static str {
    match message {
        "answers" => "answers",
        "reminder" => "reminder",
        "claimed" => "claimed",
        "closed" => "closed",
        "reopened" => "reopened",
        "deleted" => "deleted",
        _ => "ticket",
    }
}

/// Each control of a design, wherever it sits.
fn controls(blocks: &Value) -> Vec<Value> {
    let mut out = vec![];
    for b in blocks.as_array().into_iter().flatten() {
        match b["type"].as_str() {
            Some("ActionRow") => {
                out.extend(b["components"].as_array().cloned().unwrap_or_default())
            }
            Some("Section") if b["button"].is_object() => out.push(b["button"].clone()),
            Some("Container") => out.extend(controls(&b["components"])),
            _ => {}
        }
    }
    out
}

fn is_bot_control(c: &Value) -> bool {
    c["custom_id"]
        .as_str()
        .is_some_and(|id| !id.starts_with("zt:"))
        && !(c["type"] == "Button" && c["style"] == "Link")
}

/// `usage`: blocks and controls, rows, characters.
fn usage(blocks: &Value) -> (usize, usize, usize) {
    let (mut comps, mut rows, mut text) = (0, 0, 0);
    fn control(c: &Value, comps: &mut usize, text: &mut usize) {
        *comps += 1;
        if c["type"] == "Button" {
            *text += c["label"].as_str().map(str::len).unwrap_or(0);
        }
        if c["type"] == "StringSelect" {
            *text += c["placeholder"].as_str().map(str::len).unwrap_or(0);
            for o in c["options"].as_array().into_iter().flatten() {
                *text += o["label"].as_str().map(str::len).unwrap_or(0)
                    + o["description"].as_str().map(str::len).unwrap_or(0);
            }
        }
    }
    fn visit(list: &Value, comps: &mut usize, rows: &mut usize, text: &mut usize) {
        for b in list.as_array().into_iter().flatten() {
            *comps += 1;
            match b["type"].as_str() {
                Some("Text") => *text += b["content"].as_str().map(str::len).unwrap_or(0),
                Some("Section") => {
                    *text += b["text"]
                        .as_array()
                        .map(|a| a.iter().filter_map(Value::as_str).map(str::len).sum())
                        .unwrap_or(0);
                    if b["button"].is_object() {
                        control(&b["button"], comps, text);
                    }
                }
                Some("ActionRow") => {
                    *rows += 1;
                    for c in b["components"].as_array().into_iter().flatten() {
                        control(c, comps, text);
                    }
                }
                Some("Container") => visit(&b["components"], comps, rows, text),
                _ => {}
            }
        }
    }
    visit(blocks, &mut comps, &mut rows, &mut text);
    (comps, rows, text)
}

/// `problems`: what stops a design from being sent, in the studio's words.
pub fn problems(
    content: &str,
    blocks: &Value,
    place: &str,
    kinds: &[Kind],
    has_bot: bool,
) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut add = |s: std::borrow::Cow<'_, str>| {
        let s = s.into_owned();
        if !out.contains(&s) {
            out.push(s);
        }
    };
    let (comps, rows, text) = usage(blocks);
    if blocks.as_array().is_none_or(|a| a.is_empty()) {
        add(t("Add at least one block."));
    }
    if comps > 40 || rows > 5 {
        add(t(
            "Too many blocks: at most 40, and 5 rows of buttons or menus.",
        ));
    }
    if text > 4000 || content.len() > 2000 {
        add(t("Too much text for one message."));
    }
    fn visit(list: &Value, found: &mut Vec<&'static str>) {
        for b in list.as_array().into_iter().flatten() {
            match b["type"].as_str() {
                Some("Text") if b["content"].as_str().unwrap_or_default().trim().is_empty() => {
                    found.push("emptyText")
                }
                Some("Section")
                    if b["text"]
                        .as_array()
                        .map(|a| a.iter().filter_map(Value::as_str).collect::<String>())
                        .unwrap_or_default()
                        .trim()
                        .is_empty() =>
                {
                    found.push("emptyText")
                }
                Some("Gallery")
                    if !b["items"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|i| i["url"].as_str().is_some_and(|u| !u.trim().is_empty())) =>
                {
                    found.push("noImage")
                }
                Some("ActionRow") if b["components"].as_array().is_none_or(|a| a.is_empty()) => {
                    found.push("noOptions")
                }
                Some("Container") => visit(&b["components"], found),
                _ => {}
            }
        }
    }
    let mut found = vec![];
    visit(blocks, &mut found);
    for f in found {
        match f {
            "emptyText" => add(t("A text block is empty.")),
            "noImage" => add(t("A picture block needs at least one picture address.")),
            _ => add(t("A menu or row of buttons is empty.")),
        }
    }
    let all = controls(blocks);
    for c in &all {
        if c["type"] == "Button" {
            if c["label"].as_str().unwrap_or_default().trim().is_empty()
                && c["emoji"].as_str().unwrap_or_default().trim().is_empty()
            {
                add(t("Every button needs words or an emoji."));
            }
            if c["style"] == "Link" {
                let url = c["url"].as_str().unwrap_or_default();
                if !(url.starts_with("https://")
                    && url.len() > 8
                    && !url.contains(char::is_whitespace))
                {
                    add(t("A link button needs an address starting with https://"));
                }
            }
        }
        if c["type"] == "StringSelect" && c["options"].as_array().is_none_or(|a| a.is_empty()) {
            add(t("A menu or row of buttons is empty."));
        }
        if is_bot_control(c) {
            if !has_bot {
                add(t(
                    "Buttons and menus of your own need a ticket bot: connect one in Rules.",
                ));
            }
            if c["custom_id"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .is_empty()
            {
                add(t("A menu or row of buttons is empty."));
            }
        }
    }
    if all
        .iter()
        .filter(|c| {
            c["type"] == "StringSelect"
                && c["custom_id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("zt:"))
        })
        .count()
        > 1
    {
        add(t("A message holds one menu of ticket actions."));
    }
    if place == "panel"
        && kinds.is_empty()
        && all
            .iter()
            .any(|c| c["type"] == "StringSelect" && c["custom_id"] == "zt:open")
    {
        add(t("A menu or row of buttons is empty."));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_names() {
        assert_eq!(sample_name("", "support", "sara"), "ticket-0042");
        assert_eq!(
            sample_name("Help {user} {number}", "support", "sara"),
            "help-sara-0042"
        );
        assert_eq!(sample_name("---", "x", "y"), "ticket-0042");
    }

    #[test]
    fn draft_round_trip() {
        let raw = json!({ "enabled": true, "staff_roles": ["r"], "types": [{ "id": "a", "name": "Help" }], "max_open": 0 });
        let d = draft_of(&raw);
        assert_eq!(d.max_open, 1);
        assert_eq!(d.per_hour, 3);
        let body = body_of(true, &d, &[]);
        assert_eq!(body["types"][0]["name"], "Help");
        assert!(body.get("label").is_none());
    }
}
