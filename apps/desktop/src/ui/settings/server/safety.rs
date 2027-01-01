//! Safety, ported from the web's `pages.tsx` `SafetyPage`:
//! `ServerEmergency.tsx` (pause invites or DMs during a raid),
//! `AutoModSettings.tsx` with `automod.ts` (the server's filter rules and the
//! Zrzur Shield word lists) and `ServerMediaFilter.tsx` (only where the
//! server knows the sensitive-media filter).

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{
    AnyWindowHandle, App, AppContext, Context, Entity, Focusable, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_ctx};

use super::apps::{dialog_title, open_view, text_channel_name, tn, ts_unix};
use super::layout::{
    self, Need, anchor, bits, error_text, field, have, helper, missing, page_stack, start,
};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{api_call, colors};

// ------------------------------------------------------------- automod.ts

/// `MAX_RULES`: most rules a server may have (the server refuses more).
const MAX_RULES: usize = 10;
/// `INSULTS_RULE_ID`
const INSULTS_RULE_ID: &str = "preset-arabic-insults";
/// `INSULT_WORDS`: words that left the platform list; each server decides.
const INSULT_WORDS: [&str; 3] = ["يا كلب", "يا حمار", "عاهرة"];
/// `PRESETS`
const PRESETS: [&str; 3] = ["InsultsAndSlurs", "SexualContent", "SevereProfanity"];
/// `PRESET_RULE_ID`
const PRESET_RULE_ID: &str = "preset-shield";
const PRESET_ALLOW_MAX: usize = 100;
const PRESET_WORD_MAX: usize = 60;
const TRIGGER_TYPES: [&str; 4] = ["Keywords", "MentionSpam", "LinkSpam", "RepeatedMessages"];

fn trigger_type(rule: &Value) -> &str {
    rule["trigger"]["type"].as_str().unwrap_or_default()
}

fn is_preset(rule: &Value) -> bool {
    trigger_type(rule) == "Preset"
}

fn find_preset(rules: &[Value]) -> Option<&Value> {
    rules.iter().find(|r| is_preset(r))
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// `parseList`: one per line or separated by commas.
fn parse_list(text: &str) -> Vec<String> {
    text.split(['\n', ',', '،'])
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

fn format_list(v: &Value) -> String {
    strings(v).join("\n")
}

/// `defaultTrigger`
fn default_trigger(ty: &str) -> Value {
    match ty {
        "MentionSpam" => json!({ "type": ty, "max": 5 }),
        "LinkSpam" => json!({ "type": ty, "new_member_minutes": 10, "allowed_domains": [] }),
        "RepeatedMessages" => json!({ "type": ty, "channels": 3, "seconds": 30 }),
        _ => json!({ "type": "Keywords", "words": [], "allow": [] }),
    }
}

/// `newRule`: a new rule with a free id.
fn new_rule(ty: &str, existing: &[Value]) -> Value {
    let mut n = existing.len() + 1;
    while existing
        .iter()
        .any(|r| r["id"].as_str() == Some(format!("rule{n}").as_str()))
    {
        n += 1;
    }
    json!({
        "id": format!("rule{n}"),
        "name": "",
        "enabled": true,
        "trigger": default_trigger(ty),
        "actions": { "block": true },
        "exempt_roles": [],
        "exempt_channels": [],
    })
}

/// `insultsRule`
fn insults_rule(name: &str) -> Value {
    let mut rule = new_rule("Keywords", &[]);
    rule["id"] = INSULTS_RULE_ID.into();
    rule["name"] = name.into();
    rule["trigger"] = json!({ "type": "Keywords", "words": INSULT_WORDS, "allow": [] });
    rule
}

/// `togglePreset`: the presets live in one rule, which goes when the last
/// preset is switched off. A new rule blocks, like the other rules.
fn toggle_preset(rules: &[Value], preset: &str, name: &str) -> Vec<Value> {
    let current = find_preset(rules).cloned();
    let mut chosen: Vec<String> = current
        .as_ref()
        .map(|r| strings(&r["trigger"]["presets"]))
        .unwrap_or_default();
    if chosen.iter().any(|c| c == preset) {
        chosen.retain(|c| c != preset);
    } else {
        chosen.push(preset.to_owned());
    }
    let presets: Vec<&str> = PRESETS
        .iter()
        .copied()
        .filter(|p| chosen.iter().any(|c| c == p))
        .collect();
    if presets.is_empty() {
        return rules.iter().filter(|r| !is_preset(r)).cloned().collect();
    }
    let allow = current
        .as_ref()
        .map(|r| r["trigger"]["allow"].clone())
        .filter(|a| a.is_array())
        .unwrap_or(json!([]));
    let mut rule = current.clone().unwrap_or_else(|| {
        let mut r = new_rule("Keywords", rules);
        r["id"] = PRESET_RULE_ID.into();
        r
    });
    if rule["name"].as_str().unwrap_or_default().is_empty() {
        rule["name"] = name.into();
    }
    rule["trigger"] = json!({ "type": "Preset", "presets": presets, "allow": allow });
    if current.is_some() {
        rules
            .iter()
            .map(|r| {
                if is_preset(r) {
                    rule.clone()
                } else {
                    r.clone()
                }
            })
            .collect()
    } else {
        let mut out = rules.to_vec();
        out.push(rule);
        out
    }
}

/// `withPresetAllow`: cut to what the server takes.
fn with_preset_allow(mut rule: Value, allow: Vec<String>) -> Value {
    let mut words: Vec<String> = vec![];
    for w in allow {
        if w.chars().count() <= PRESET_WORD_MAX && !words.contains(&w) {
            words.push(w);
        }
    }
    words.truncate(PRESET_ALLOW_MAX);
    rule["trigger"]["allow"] = json!(words);
    rule
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.)
}

/// `draftProblem`
fn draft_problem(rule: &Value) -> Option<&'static str> {
    if rule["name"].as_str().unwrap_or_default().trim().is_empty() {
        return Some("name");
    }
    let tr = &rule["trigger"];
    match trigger_type(rule) {
        "Keywords" if strings(&tr["words"]).is_empty() => return Some("words"),
        "MentionSpam" if !(1. ..=50.).contains(&num(&tr["max"])) => return Some("number"),
        "RepeatedMessages"
            if !((2. ..=20.).contains(&num(&tr["channels"]))
                && (1. ..=3600.).contains(&num(&tr["seconds"]))) =>
        {
            return Some("number");
        }
        "LinkSpam"
            if num(&tr["new_member_minutes"]) == 0.
                && strings(&tr["allowed_domains"]).is_empty() =>
        {
            return Some("links");
        }
        _ => {}
    }
    let a = &rule["actions"];
    let alert = a["alert_channel"].as_str().is_some_and(|s| !s.is_empty());
    if !a["block"].as_bool().unwrap_or(false) && !alert && num(&a["timeout_minutes"]) == 0. {
        return Some("action");
    }
    None
}

/// `upsertRule`: replace or add a rule, keeping the order.
fn upsert(rules: &[Value], rule: Value) -> Vec<Value> {
    let id = rule["id"].as_str().unwrap_or_default().to_owned();
    if rules.iter().any(|r| r["id"].as_str() == Some(id.as_str())) {
        rules
            .iter()
            .map(|r| {
                if r["id"].as_str() == Some(id.as_str()) {
                    rule.clone()
                } else {
                    r.clone()
                }
            })
            .collect()
    } else {
        let mut out = rules.to_vec();
        out.push(rule);
        out
    }
}

fn type_name(ty: &str) -> String {
    match ty {
        "MentionSpam" => t("Mention spam"),
        "LinkSpam" => t("Link spam"),
        "RepeatedMessages" => t("Repeated messages"),
        _ => t("Blocked words"),
    }
    .into_owned()
}

fn type_icon(ty: &str) -> L {
    match ty {
        "MentionSpam" => L::AtSign,
        "LinkSpam" => L::Link,
        "RepeatedMessages" => L::Copy,
        _ => L::Type,
    }
}

fn problem_text(rule: &Value) -> Option<String> {
    Some(
        match draft_problem(rule)? {
            "name" => t("Give the rule a name."),
            "words" => t("Add at least one word or phrase."),
            "number" => t("Check the numbers."),
            "links" => t("Choose new members, allowed domains, or both."),
            _ => t("Choose at least one action."),
        }
        .into_owned(),
    )
}

fn preset_name(p: &str) -> String {
    match p {
        "InsultsAndSlurs" => t("Insults and slurs"),
        "SexualContent" => t("Sexual content"),
        _ => t("Severe profanity"),
    }
    .into_owned()
}

fn preset_description(p: &str) -> String {
    match p {
        "InsultsAndSlurs" => t("Insults, slurs and hateful names for people."),
        "SexualContent" => t("Sexual words and phrases."),
        _ => t("The strongest swear words; mild cursing is fine."),
    }
    .into_owned()
}

fn preset_icon(p: &str) -> L {
    match p {
        "InsultsAndSlurs" => L::OctagonAlert,
        "SexualContent" => L::EyeOff,
        _ => L::MessageCircle,
    }
}

/// The timeout choices of a rule (minutes).
fn timeouts() -> Vec<(u64, String)> {
    vec![
        (0, t("Off").into_owned()),
        (1, t("1 minute").into_owned()),
        (10, t("10 minutes").into_owned()),
        (60, t("1 hour").into_owned()),
        (1440, t("1 day").into_owned()),
        (10080, t("7 days").into_owned()),
    ]
}

/// `TextField rows=…`: the label and a multi-line field box.
fn area_field(
    p: &Palette,
    id: &'static str,
    label: String,
    input: &Entity<TextareaState>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    let focus = input.read(cx).focus_handle(cx).is_focused(window);
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(start(text(
            label,
            13.,
            20.,
            FontWeight::SEMIBOLD,
            if focus { p.fg_primary } else { p.fg_secondary },
        )))
        .child(crate::ui::kit::text_field::textarea_field(
            id,
            input,
            crate::ui::kit::text_field::FieldLook::default().height(64.),
            window,
            cx,
        ))
}

/// A labelled select (`FloatingSelect label=…`).
fn labelled(p: &Palette, label: String, select: impl IntoElement) -> gpui::Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(8.))
        .child(start(text(
            label,
            13.,
            20.,
            FontWeight::SEMIBOLD,
            p.fg_secondary,
        )))
        .child(select)
}

/// A select of `(value, name)` choices that calls `pick` with the value.
fn choice_select<T: Clone + 'static>(
    p: &Palette,
    id: impl Into<gpui::ElementId>,
    current: String,
    width: f32,
    choices: Vec<(T, String)>,
    pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let pick = std::rc::Rc::new(pick);
    parts::select(p, id, current, width, move |mut menu, _, _| {
        for (v, name) in choices.clone() {
            let pick = pick.clone();
            menu = menu.item(
                SelectItem::new(name).on_click(move |_, window, cx| pick(v.clone(), window, cx)),
            );
        }
        menu
    })
}

/// The server's text channels, in its order.
fn text_channels(s: &AppState, server: &str) -> Vec<(String, String)> {
    let ids = s
        .store
        .servers
        .get(server)
        .map(|v| v.channels.clone())
        .unwrap_or_default();
    ids.into_iter()
        .filter_map(|id| {
            s.store
                .channels
                .get(&id)
                .and_then(text_channel_name)
                .map(|n| (id.clone(), n.to_owned()))
        })
        .collect()
}

// ------------------------------------------------------------- the page

#[derive(Clone, Copy, PartialEq)]
enum PauseKind {
    Invites,
    Dms,
}

pub struct SafetyPage {
    state: Entity<AppState>,
    server: String,
    // emergency
    pending: bool,
    pause_error: Option<String>,
    hours: (u8, u8),
    // automod
    rules: Option<Result<Vec<Value>, String>>,
    saving: bool,
    error: Option<String>,
    allow: Entity<TextareaState>,
    /// The allow field shows the saved list again (it needs a window).
    sync_allow: bool,
    // sensitive media
    media_pending: bool,
    media_error: Option<String>,
}

impl SafetyPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let allow = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .placeholder(t("Words that are fine, one per line").into_owned())
        });
        // the web saves the list when the field is left
        cx.subscribe_in(&allow, window, |this, input, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Blur) {
                let words = parse_list(&input.read(cx).value());
                this.save_preset_rule(move |r| with_preset_allow(r, words), cx);
            }
        })
        .detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // pauses end by themselves: look at the clock every minute
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(60))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        // debug: `pause-invites <0|1|6|12|24>`, `pause-dms <…>`,
        // `automod-add`, `automod-edit` (the first rule), `automod-preset
        // <InsultsAndSlurs|SexualContent|SevereProfanity>`, `automod-insults`,
        // `media-filter`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let hours = cmd.arg.parse::<u8>().unwrap_or(1);
                    match cmd.name.as_str() {
                        "pause-invites" => this.pause(PauseKind::Invites, hours, cx),
                        "pause-dms" => this.pause(PauseKind::Dms, hours, cx),
                        "automod-add" => this.add_rule(window, cx),
                        "automod-edit" => {
                            if let Some(rule) = this.listed().first().cloned() {
                                this.open(rule, false, window, cx);
                            }
                        }
                        "automod-preset" => {
                            let name = t("Commonly flagged words").into_owned();
                            if let Some(rules) = this.loaded() {
                                let next = toggle_preset(&rules, &cmd.arg, &name);
                                this.save(next, None, cx);
                            }
                        }
                        "automod-insults" => this.add_insults(cx),
                        "media-filter" => this.toggle_media(cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut page = Self {
            state,
            server,
            pending: false,
            pause_error: None,
            hours: (1, 1),
            rules: None,
            saving: false,
            error: None,
            allow,
            sync_allow: false,
            media_pending: false,
            media_error: None,
        };
        page.load_rules(cx);
        page
    }

    // ------------------------------------------------------------ emergency

    fn paused_until(&self, s: &AppState, kind: PauseKind) -> Option<i64> {
        let sv = s.store.servers.get(&self.server)?;
        let until = match kind {
            PauseKind::Invites => sv.invites_paused_until.as_ref(),
            PauseKind::Dms => sv.dms_paused_until.as_ref(),
        }
        .and_then(ts_unix)?;
        (until > chrono::Utc::now().timestamp()).then_some(until)
    }

    /// `pause(kind, hours)`: 0 ends it now. The server enforces it.
    fn pause(&mut self, kind: PauseKind, hours: u8, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        if !have(s, &self.server, bits::MANAGE_SERVER) || self.pending {
            return;
        }
        self.pending = true;
        self.pause_error = None;
        cx.notify();
        let id = self.server.clone();
        let body = match kind {
            PauseKind::Invites => json!({ "invites_hours": hours }),
            PauseKind::Dms => json!({ "dms_hours": hours }),
        };
        api_call(
            &self.state,
            cx,
            move |api| async move { api.pause_server(&id, &body).await },
            |this: &mut Self, r, cx| {
                this.pending = false;
                match r {
                    Ok(server) => this.keep_server_fields(
                        &server,
                        &["invites_paused_until", "dms_paused_until"],
                        cx,
                    ),
                    Err(e) => this.pause_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// The answer's fields in the store at once (the event follows).
    fn keep_server_fields(&self, server: &Value, keys: &[&str], cx: &mut Context<Self>) {
        let id = self.server.clone();
        let server = server.clone();
        let keys: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        self.state.update(cx, |s, cx| {
            if let Some(sv) = s.store.servers.get_mut(&id) {
                for key in &keys {
                    let v = server.get(key).cloned().unwrap_or(Value::Null);
                    match key.as_str() {
                        "invites_paused_until" => {
                            sv.invites_paused_until = serde_json::from_value(v).ok().flatten()
                        }
                        "dms_paused_until" => {
                            sv.dms_paused_until = serde_json::from_value(v).ok().flatten()
                        }
                        "media_filter" => sv.media_filter = v.as_bool().unwrap_or(false),
                        _ => {}
                    }
                }
            }
            cx.notify();
        });
    }

    fn pause_row(
        &self,
        p: &Palette,
        kind: PauseKind,
        can_manage: bool,
        cx: &mut Context<Self>,
    ) -> parts::Row {
        let s = self.state.read(cx);
        let until = self.paused_until(s, kind);
        let (id, icon, title, off) = match kind {
            PauseKind::Invites => (
                "pause-invites",
                L::Link,
                t("Pause invites"),
                t("Nobody can join with an invite, the custom link or Discover."),
            ),
            PauseKind::Dms => (
                "pause-dms",
                L::MessageCircle,
                t("Pause direct messages"),
                t("Members who aren't friends can't message each other."),
            ),
        };
        let title = title.into_owned();
        let disabled = !can_manage || self.pending;
        let mut r = row(id, title.clone()).icon(icon);
        match until {
            Some(until) => {
                let time =
                    crate::ui::time::timestamp(until, zrzur_markdown::TimestampStyle::ShortTime);
                r = r
                    .description_el(div().text_color(p.warning).child(
                        crate::ui::dir_text::says_line(tn("Paused until {0}.", &[&time])),
                    ))
                    .control(
                        parts::button(
                            p,
                            SharedString::from(format!("{id}-end")),
                            t("End now").into_owned(),
                            Variant::Tonal,
                        )
                        .h(px(32.))
                        .when(disabled, |d| d.opacity(0.5))
                        .when(!disabled, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| this.pause(kind, 0, cx)))
                        }),
                    );
            }
            None => {
                let current = match kind {
                    PauseKind::Invites => self.hours.0,
                    PauseKind::Dms => self.hours.1,
                };
                let durations: Vec<(u8, String)> = vec![
                    (1, t("1 hour").into_owned()),
                    (6, t("6 hours").into_owned()),
                    (12, t("12 hours").into_owned()),
                    (24, t("1 day").into_owned()),
                ];
                let label = durations
                    .iter()
                    .find(|d| d.0 == current)
                    .map(|d| d.1.clone())
                    .unwrap_or_default();
                let me = cx.entity().downgrade();
                let select = choice_select(
                    p,
                    SharedString::from(format!("{id}-hours")),
                    label,
                    130.,
                    durations,
                    move |h, _, cx| {
                        let _ = me.update(cx, |this, cx| {
                            match kind {
                                PauseKind::Invites => this.hours.0 = h,
                                PauseKind::Dms => this.hours.1 = h,
                            }
                            cx.notify();
                        });
                    },
                );
                r =
                    r.description(off.into_owned()).control(
                        hrow()
                            .gap(px(8.))
                            .items_center()
                            .child(div().when(disabled, |d| d.opacity(0.5)).child(select))
                            .child(
                                parts::button(
                                    p,
                                    SharedString::from(format!("{id}-go")),
                                    t("Pause").into_owned(),
                                    Variant::Tonal,
                                )
                                .h(px(32.))
                                .when(disabled, |d| d.opacity(0.5))
                                .when(!disabled, |d| {
                                    d.on_click(cx.listener(move |this, _, _, cx| {
                                        this.pause(kind, current, cx)
                                    }))
                                }),
                            ),
                    );
            }
        }
        r
    }

    fn emergency(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let can_manage = have(s, &self.server, bits::MANAGE_SERVER);
        let level = s
            .store
            .servers
            .get(&self.server)
            .and_then(|v| v.verification_level.as_ref())
            .and_then(|l| serde_json::to_value(l).ok())
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| "None".into());
        let level_name = match level.as_str() {
            "None" => t("None").into_owned(),
            "Low" => t("Low").into_owned(),
            "Medium" => t("Medium").into_owned(),
            "High" => t("High").into_owned(),
            other => other.to_owned(),
        };
        let mut pauses = parts::section(t("Emergency").into_owned())
            .description(t("Pause invites or messages during a raid.").into_owned())
            .row(self.pause_row(p, PauseKind::Invites, can_manage, cx))
            .row(self.pause_row(p, PauseKind::Dms, can_manage, cx));
        if let Some(e) = self.pause_error.clone() {
            pauses = pauses.row(row("pause-error", e).icon(L::CircleAlert).danger(true));
        }
        let (st1, sv1) = (self.state.clone(), self.server.clone());
        let (st2, sv2) = (self.state.clone(), self.server.clone());
        let lasting = parts::section(t("Lasting protection").into_owned())
            .row(
                row(
                    "protect-verification",
                    t_ctx("server-settings", "Verification").into_owned(),
                )
                .icon(L::BadgeCheck)
                .description(tn("Now: {0}. Raise it during a raid.", &[&level_name]))
                .navigational()
                .on_click(move |_, cx| layout::navigate(&st1, &sv1, "joining", cx)),
            )
            .row(
                row("protect-filters", t("Filters").into_owned())
                    .icon(L::Funnel)
                    .description(t("Block spam, links and words before they post.").into_owned())
                    .navigational()
                    .on_click(move |_, cx| layout::navigate(&st2, &sv2, "safety", cx)),
            );
        v_flex()
            .w_full()
            .gap(px(24.))
            .child(pauses.render(p))
            .child(lasting.render(p))
    }

    // ------------------------------------------------------------ automod

    fn load_rules(&mut self, cx: &mut Context<Self>) {
        let id = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.server_automod(&id).await },
            |this: &mut Self, r, cx| {
                this.rules = Some(r.map(|v| v["rules"].as_array().cloned().unwrap_or_default()));
                this.sync_allow = true;
                cx.notify();
            },
        );
    }

    fn loaded(&self) -> Option<Vec<Value>> {
        self.rules.as_ref().and_then(|r| r.as_ref().ok()).cloned()
    }

    /// The rules listed one by one: all but the one that holds the presets.
    fn listed(&self) -> Vec<Value> {
        self.loaded()
            .unwrap_or_default()
            .into_iter()
            .filter(|r| !is_preset(r))
            .collect()
    }

    /// `save(next)`: the whole list; closes `close` dialogs when it worked.
    fn save(
        &mut self,
        next: Vec<Value>,
        close: Option<(AnyWindowHandle, usize, Option<Entity<RuleDialog>>)>,
        cx: &mut Context<Self>,
    ) {
        self.saving = true;
        self.error = None;
        cx.notify();
        let id = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.save_server_automod(&id, &json!(next)).await },
            move |this: &mut Self, r, cx| {
                this.saving = false;
                match r {
                    Ok(v) => {
                        this.rules = Some(Ok(v["rules"].as_array().cloned().unwrap_or_default()));
                        this.sync_allow = true;
                        if let Some((handle, count, _)) = &close {
                            let count = *count;
                            let _ = handle.update(cx, |_, w, cx| {
                                for _ in 0..count {
                                    w.close_dialog(cx);
                                }
                            });
                        }
                    }
                    Err(e) => match close.as_ref().and_then(|c| c.2.clone()) {
                        Some(dialog) => dialog.update(cx, |d, cx| {
                            d.saving = false;
                            d.error = Some(e);
                            cx.notify();
                        }),
                        None => this.error = Some(e),
                    },
                }
                cx.notify();
            },
        );
    }

    /// `savePresetRule`: after a change, when it still has an action.
    fn save_preset_rule(&mut self, change: impl FnOnce(Value) -> Value, cx: &mut Context<Self>) {
        let Some(rules) = self.loaded() else { return };
        let Some(current) = find_preset(&rules).cloned() else {
            return;
        };
        let next = change(current.clone());
        if next == current {
            return;
        }
        if draft_problem(&next) == Some("action") {
            self.error = Some(t("Choose at least one action.").into_owned());
            cx.notify();
            return;
        }
        self.save(upsert(&rules, next), None, cx);
    }

    fn add_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rules) = self.loaded() else { return };
        if rules.len() >= MAX_RULES {
            return;
        }
        self.open(new_rule("Keywords", &rules), true, window, cx);
    }

    fn add_insults(&mut self, cx: &mut Context<Self>) {
        let Some(mut rules) = self.loaded() else {
            return;
        };
        if rules.len() >= MAX_RULES
            || rules
                .iter()
                .any(|r| r["id"].as_str() == Some(INSULTS_RULE_ID))
        {
            return;
        }
        rules.push(insults_rule(&t("Arabic insults")));
        self.save(rules, None, cx);
    }

    fn open(&mut self, rule: Value, is_new: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        let page = cx.entity().downgrade();
        let s = self.state.read(cx);
        let channels = text_channels(s, &self.server);
        let mut roles: Vec<(String, String, i64)> = s
            .store
            .servers
            .get(&self.server)
            .map(|v| {
                v.roles
                    .iter()
                    .map(|(id, r)| (id.clone(), r.name.clone(), r.rank))
                    .collect()
            })
            .unwrap_or_default();
        roles.sort_by(|a, b| a.2.cmp(&b.2).then(a.0.cmp(&b.0)));
        let roles = roles.into_iter().map(|r| (r.0, r.1)).collect();
        let view = cx.new(|cx| RuleDialog::new(page, rule, is_new, channels, roles, window, cx));
        open_view(window, cx, view, 520.);
    }

    fn automod(
        &mut self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let loaded = self.loaded();
        let count = loaded.as_ref().map(|r| r.len()).unwrap_or(0);
        let add_disabled = loaded.is_none() || count >= MAX_RULES;
        let add = parts::icon_button(
            p,
            "automod-add",
            L::Plus,
            t("Add rule").into_owned(),
            Variant::Filled,
        )
        .when(add_disabled, |d| d.opacity(0.5))
        .when(!add_disabled, |d| {
            d.on_click(cx.listener(|this, _, window, cx| this.add_rule(window, cx)))
        });
        let mut rules = parts::section(t("Filters").into_owned())
            .description(format!(
                "{} {}",
                t("Rules that stop spam, bad words and unwanted links."),
                t("Bots and the owner are not checked.")
            ))
            .aside(add);
        let listed = self.listed();
        match &self.rules {
            None => rules = rules.row(row("automod-loading", t("Loading rules…").into_owned()).icon(L::ShieldCheck)),
            Some(Err(_)) => rules = rules.row(row("automod-error", t("Rules couldn't be loaded").into_owned()).icon(L::CircleAlert).danger(true)),
            Some(Ok(_)) if listed.is_empty() => {
                rules = rules.row(
                    row("automod-none", t("No rules yet").into_owned())
                        .icon(L::ShieldCheck)
                        .description(t("Block words, mention spam, links from new members or the same message in many channels.").into_owned()),
                )
            }
            Some(Ok(_)) => {
                for rule in listed {
                    let ty = trigger_type(&rule).to_owned();
                    let mut parts_list = vec![type_name(&ty)];
                    if rule["actions"]["block"].as_bool().unwrap_or(false) {
                        parts_list.push(t("blocks").into_owned());
                    }
                    if rule["actions"]["alert_channel"].as_str().is_some_and(|s| !s.is_empty()) {
                        parts_list.push(t("alerts").into_owned());
                    }
                    if num(&rule["actions"]["timeout_minutes"]) > 0. {
                        parts_list.push(t("times out").into_owned());
                    }
                    let id = rule["id"].as_str().unwrap_or_default().to_owned();
                    let enabled = rule["enabled"].as_bool() != Some(false);
                    let saving = self.saving;
                    let me = cx.entity().downgrade();
                    let r1 = rule.clone();
                    let r2 = rule.clone();
                    let me2 = me.clone();
                    rules = rules.row(
                        row(SharedString::from(format!("automod-{id}")), rule["name"].as_str().unwrap_or_default().to_owned())
                            .icon(type_icon(&ty))
                            .description(parts_list.join(" · "))
                            .on_click(move |window, cx| {
                                let rule = r1.clone();
                                let _ = me.update(cx, |this, cx| this.open(rule, false, window, cx));
                            })
                            .control(div().when(saving, |d| d.opacity(0.5)).child(parts::toggle(
                                p,
                                SharedString::from(format!("automod-on-{id}")),
                                enabled,
                                move |on, _, cx| {
                                    if saving {
                                        return;
                                    }
                                    let mut rule = r2.clone();
                                    rule["enabled"] = on.into();
                                    let _ = me2.update(cx, |this, cx| {
                                        if let Some(rules) = this.loaded() {
                                            this.save(upsert(&rules, rule), None, cx);
                                        }
                                    });
                                },
                            ))),
                    );
                }
            }
        }
        if let Some(all) = &loaded
            && !all
                .iter()
                .any(|r| r["id"].as_str() == Some(INSULTS_RULE_ID))
        {
            let blocked = self.saving || all.len() >= MAX_RULES;
            let me = cx.entity().downgrade();
            rules = rules.row(
                row("automod-insults", t("Arabic insults").into_owned())
                    .icon(L::ShieldCheck)
                    .description(t("An optional list that blocks common Arabic insults. Switch it on and it becomes a rule you can edit.").into_owned())
                    .control(div().when(blocked, |d| d.opacity(0.5)).child(parts::toggle(p, "automod-insults-on", false, move |_, _, cx| {
                        if !blocked {
                            let _ = me.update(cx, |this, cx| this.add_insults(cx));
                        }
                    }))),
            );
        }
        if let Some(e) = self.error.clone() {
            rules = rules.row(row("automod-save-error", e).icon(L::CircleAlert));
        }

        // ----- Zrzur Shield word lists
        let preset_rule = loaded.as_ref().and_then(|r| find_preset(r).cloned());
        let chosen = preset_rule
            .as_ref()
            .map(|r| strings(&r["trigger"]["presets"]))
            .unwrap_or_default();
        let mut shield = parts::section(t("Commonly flagged words (Zrzur Shield)").into_owned()).description(
            t("Word lists kept by Zrzur Shield. They are checked in this server's channels only, never in direct messages, and do only what you choose here. Together they count as one rule.")
                .into_owned(),
        );
        for preset in PRESETS {
            let blocked =
                loaded.is_none() || self.saving || (preset_rule.is_none() && count >= MAX_RULES);
            let me = cx.entity().downgrade();
            shield = shield.row(
                row(
                    SharedString::from(format!("automod-preset-{preset}")),
                    preset_name(preset),
                )
                .icon(preset_icon(preset))
                .description(preset_description(preset))
                .control(div().when(blocked, |d| d.opacity(0.5)).child(parts::toggle(
                    p,
                    SharedString::from(format!("automod-preset-on-{preset}")),
                    chosen.iter().any(|c| c == preset),
                    move |_, _, cx| {
                        if blocked {
                            return;
                        }
                        let _ = me.update(cx, |this, cx| {
                            if let Some(rules) = this.loaded() {
                                let next =
                                    toggle_preset(&rules, preset, &t("Commonly flagged words"));
                                this.save(next, None, cx);
                            }
                        });
                    },
                ))),
            );
        }
        if let Some(rule) = preset_rule {
            if self.sync_allow && !self.allow.read(cx).focus_handle(cx).is_focused(window) {
                self.sync_allow = false;
                let v = format_list(&rule["trigger"]["allow"]);
                self.allow.update(cx, |i, cx| i.set_value(v, window, cx));
            }
            let saving = self.saving;
            let me = cx.entity().downgrade();
            shield = shield.row(
                row("automod-preset-block", t("Block the message").into_owned())
                    .description(t("The member sees the rule's name as the reason.").into_owned())
                    .control(div().when(saving, |d| d.opacity(0.5)).child(parts::toggle(
                        p,
                        "automod-preset-block-on",
                        rule["actions"]["block"].as_bool().unwrap_or(false),
                        move |on, _, cx| {
                            if saving {
                                return;
                            }
                            let _ = me.update(cx, |this, cx| {
                                this.save_preset_rule(
                                    move |mut r| {
                                        r["actions"]["block"] = on.into();
                                        r
                                    },
                                    cx,
                                )
                            });
                        },
                    ))),
            );
            let channels = text_channels(self.state.read(cx), &self.server);
            let fields = action_selects(p, "automod-preset", &rule, &channels, {
                let me = cx.entity().downgrade();
                move |change, _, cx| {
                    let _ = me.update(cx, |this, cx| this.save_preset_rule(change, cx));
                }
            });
            shield = shield.child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .pt(px(12.))
                    .px(px(16.))
                    .pb(px(16.))
                    .child(fields)
                    .child(area_field(
                        p,
                        "automod-preset-allow",
                        t("Always allowed").into_owned(),
                        &self.allow,
                        window,
                        cx,
                    ))
                    .child(helper(
                        p,
                        t("Up to 100 words, each up to 60 letters.").into_owned(),
                    )),
            );
        }
        v_flex()
            .w_full()
            .gap(px(24.))
            .child(rules.render(p))
            .child(shield.render(p))
    }

    // ------------------------------------------------------------ sensitive media

    /// `mediaSafetyOn`: whether this server knows the filter at all.
    fn media_safety_on(s: &AppState) -> bool {
        s.config
            .as_ref()
            .and_then(|c| c.features.pointer("/media_safety/enabled"))
            .and_then(|v| v.as_bool())
            == Some(true)
    }

    fn toggle_media(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        if !have(s, &self.server, bits::MANAGE_SERVER) || self.media_pending {
            return;
        }
        let on = s
            .store
            .servers
            .get(&self.server)
            .is_some_and(|v| v.media_filter);
        self.media_pending = true;
        self.media_error = None;
        cx.notify();
        let id = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.edit_server_json(&id, &json!({ "media_filter": !on }))
                    .await
            },
            |this: &mut Self, r, cx| {
                this.media_pending = false;
                match r {
                    Ok(server) => this.keep_server_fields(&server, &["media_filter"], cx),
                    Err(e) => this.media_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn media(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let can_manage = have(s, &self.server, bits::MANAGE_SERVER);
        let on = s
            .store
            .servers
            .get(&self.server)
            .is_some_and(|v| v.media_filter);
        let disabled = !can_manage || self.media_pending;
        let me = cx.entity().downgrade();
        let me2 = me.clone();
        let row_el = row("media-filter", t("Blur sensitive pictures for everyone").into_owned())
            .icon(L::EyeOff)
            .description(t("Members' devices check pictures and blur the ones that may be sexual, even for members who chose to see them.").into_owned())
            .disabled(disabled)
            .on_click(move |_, cx| {
                let _ = me.update(cx, |this, cx| this.toggle_media(cx));
            })
            .control(parts::toggle(p, "media-filter-on", on, move |_, _, cx| {
                if !disabled {
                    let _ = me2.update(cx, |this, cx| this.toggle_media(cx));
                }
            }));
        v_flex()
            .w_full()
            .gap(px(16.))
            .child(parts::untitled().row(row_el).render(p))
            .child(parts::note(
                p,
                t("Nothing is checked on Zrzur's servers.").into_owned(),
            ))
            .when_some(self.media_error.clone(), |d, e| d.child(error_text(p, e)))
    }
}

/// The "Send an alert to" and "Time out for" selects of a rule; `change`
/// gets the edit to apply.
fn action_selects(
    p: &Palette,
    id: &str,
    rule: &Value,
    channels: &[(String, String)],
    change: impl Fn(Box<dyn FnOnce(Value) -> Value>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let change = std::rc::Rc::new(change);
    let alert = rule["actions"]["alert_channel"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let mut alert_choices: Vec<(String, String)> = vec![(String::new(), t("Off").into_owned())];
    alert_choices.extend(
        channels
            .iter()
            .map(|(id, name)| (id.clone(), format!("#{name}"))),
    );
    let alert_label = alert_choices
        .iter()
        .find(|c| c.0 == alert)
        .map(|c| c.1.clone())
        .unwrap_or_else(|| t("Off").into_owned());
    let timeout = num(&rule["actions"]["timeout_minutes"]) as u64;
    let timeout_label = timeouts()
        .into_iter()
        .find(|c| c.0 == timeout)
        .map(|c| c.1)
        .unwrap_or_else(|| t("Off").into_owned());
    let c1 = change.clone();
    let c2 = change.clone();
    hrow()
        .w_full()
        .gap(px(8.))
        .child(labelled(
            p,
            t("Send an alert to").into_owned(),
            choice_select(
                p,
                SharedString::from(format!("{id}-alert")),
                alert_label,
                220.,
                alert_choices,
                move |v: String, w, cx| {
                    c1(
                        Box::new(move |mut r| {
                            r["actions"]["alert_channel"] =
                                if v.is_empty() { Value::Null } else { v.into() };
                            r
                        }),
                        w,
                        cx,
                    )
                },
            ),
        ))
        .child(labelled(
            p,
            t("Time out for").into_owned(),
            choice_select(
                p,
                SharedString::from(format!("{id}-timeout")),
                timeout_label,
                220.,
                timeouts(),
                move |v: u64, w, cx| {
                    c2(
                        Box::new(move |mut r| {
                            r["actions"]["timeout_minutes"] =
                                if v == 0 { Value::Null } else { v.into() };
                            r
                        }),
                        w,
                        cx,
                    )
                },
            ),
        ))
}

impl Render for SafetyPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let emergency = self.emergency(&p, cx).into_any_element();
        let automod = self.automod(&p, window, cx).into_any_element();
        let s = self.state.read(cx);
        let media_on = Self::media_safety_on(s);
        let needs = missing(s, &self.server, Need::ManageServer);
        let media = media_on.then(|| (needs, self.media(&p, cx).into_any_element()));
        page_stack()
            .child(anchor(&p, "emergency", None, None, None, emergency))
            .child(anchor(&p, "filters", None, None, None, automod))
            .when_some(media, |d, (needs, body)| {
                d.child(anchor(
                    &p,
                    "sensitive-media",
                    Some(t("Sensitive media").into_owned().into()),
                    None,
                    needs,
                    body,
                ))
            })
    }
}

// ------------------------------------------------------------- rule dialog

/// "New rule" / "Edit rule".
struct RuleDialog {
    page: WeakEntity<SafetyPage>,
    rule: Value,
    is_new: bool,
    channels: Vec<(String, String)>,
    roles: Vec<(String, String)>,
    name: Entity<InputState>,
    words: Entity<TextareaState>,
    allow: Entity<TextareaState>,
    max: Entity<InputState>,
    domains: Entity<TextareaState>,
    repeat_channels: Entity<InputState>,
    seconds: Entity<InputState>,
    saving: bool,
    error: Option<String>,
}

impl RuleDialog {
    fn new(
        page: WeakEntity<SafetyPage>,
        rule: Value,
        is_new: bool,
        channels: Vec<(String, String)>,
        roles: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tr = rule["trigger"].clone();
        let plain = |v: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).default_value(v))
        };
        let area =
            |v: String, rows: usize, ph: String, window: &mut Window, cx: &mut Context<Self>| {
                cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .rows(rows)
                        .placeholder(ph)
                        .default_value(v)
                })
            };
        let number = |v: &Value| {
            if v.is_null() {
                String::new()
            } else {
                v.to_string()
            }
        };
        let name = plain(
            rule["name"].as_str().unwrap_or_default().to_owned(),
            window,
            cx,
        );
        let words = area(
            format_list(&tr["words"]),
            4,
            t("One per line. Put * at the start or end to match part of a word.").into_owned(),
            window,
            cx,
        );
        let allow = area(
            format_list(&tr["allow"]),
            2,
            t("Words that are fine, one per line").into_owned(),
            window,
            cx,
        );
        let max = plain(number(&tr["max"]), window, cx);
        let domains = area(
            format_list(&tr["allowed_domains"]),
            2,
            t("One per line, for example zrzur.com").into_owned(),
            window,
            cx,
        );
        let repeat_channels = plain(number(&tr["channels"]), window, cx);
        let seconds = plain(number(&tr["seconds"]), window, cx);
        for input in [&name, &max, &repeat_channels, &seconds] {
            cx.observe(input, |this: &mut Self, _, cx| {
                this.sync(cx);
                cx.notify();
            })
            .detach();
        }
        for input in [&words, &allow, &domains] {
            cx.observe(input, |this: &mut Self, _, cx| {
                this.sync(cx);
                cx.notify();
            })
            .detach();
        }
        Self {
            page,
            rule,
            is_new,
            channels,
            roles,
            name,
            words,
            allow,
            max,
            domains,
            repeat_channels,
            seconds,
            saving: false,
            error: None,
        }
    }

    /// The fields into the draft.
    fn sync(&mut self, cx: &App) {
        let value = |i: &Entity<InputState>| i.read(cx).value().to_string();
        let area = |i: &Entity<TextareaState>| i.read(cx).value().to_string();
        let number = |i: &Entity<InputState>| {
            let v = value(i);
            let n = if v.trim().is_empty() {
                0.
            } else {
                v.trim().parse::<f64>().unwrap_or(f64::NAN)
            };
            if n.is_finite() && n.fract() == 0. {
                json!(n as i64)
            } else {
                json!(n.is_finite().then_some(n).unwrap_or(-1.))
            }
        };
        self.rule["name"] = value(&self.name).into();
        match trigger_type(&self.rule).to_owned().as_str() {
            "Keywords" => {
                self.rule["trigger"]["words"] = json!(parse_list(&area(&self.words)));
                self.rule["trigger"]["allow"] = json!(parse_list(&area(&self.allow)));
            }
            "MentionSpam" => self.rule["trigger"]["max"] = number(&self.max),
            "LinkSpam" => {
                self.rule["trigger"]["allowed_domains"] = json!(parse_list(&area(&self.domains)))
            }
            "RepeatedMessages" => {
                self.rule["trigger"]["channels"] = number(&self.repeat_channels);
                self.rule["trigger"]["seconds"] = number(&self.seconds);
            }
            _ => {}
        }
    }

    fn set_type(&mut self, ty: &str, window: &mut Window, cx: &mut Context<Self>) {
        let tr = default_trigger(ty);
        self.rule["trigger"] = tr.clone();
        let number = |v: &Value| {
            if v.is_null() {
                String::new()
            } else {
                v.to_string()
            }
        };
        let sets: [(&Entity<InputState>, String); 3] = [
            (&self.max, number(&tr["max"])),
            (&self.repeat_channels, number(&tr["channels"])),
            (&self.seconds, number(&tr["seconds"])),
        ];
        for (input, v) in sets {
            input.update(cx, |i, cx| i.set_value(v, window, cx));
        }
        for input in [&self.words, &self.allow, &self.domains] {
            input.update(cx, |i, cx| i.set_value(String::new(), window, cx));
        }
        self.rule["trigger"] = tr;
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync(cx);
        if self.saving || draft_problem(&self.rule).is_some() {
            return;
        }
        self.saving = true;
        self.error = None;
        cx.notify();
        let rule = self.rule.clone();
        let me = cx.entity();
        let handle = window.window_handle();
        let _ = self.page.update(cx, |page, cx| {
            let rules = page.loaded().unwrap_or_default();
            page.save(upsert(&rules, rule), Some((handle, 1, Some(me))), cx);
        });
    }

    fn ask_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.rule["name"].as_str().unwrap_or_default().to_owned();
        let id = self.rule["id"].as_str().unwrap_or_default().to_owned();
        let page = self.page.clone();
        layout::confirm(
            window,
            cx,
            t("Delete this rule?").into_owned(),
            tn("\"{0}\" stops filtering messages right away.", &[&name]),
            t("Delete rule").into_owned(),
            true,
            move |dialog, window, cx| {
                let handle = window.window_handle();
                let id = id.clone();
                let done = page.update(cx, |page, cx| {
                    let rules: Vec<Value> = page
                        .loaded()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|r| r["id"].as_str() != Some(id.as_str()))
                        .collect();
                    // closes this question and the rule dialog
                    page.save(rules, Some((handle, 2, None)), cx);
                });
                if done.is_err() {
                    dialog.update(cx, |d, cx| d.finish(None, cx));
                }
            },
        );
    }

    fn chip(
        &self,
        p: &Palette,
        id: String,
        label: String,
        on: bool,
        list: &'static str,
        item: String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let accent = p.accent;
        hrow()
            .id(SharedString::from(id))
            .flex_none()
            .min_h(px(32.))
            .px(px(10.))
            .gap(px(6.))
            .items_center()
            .rounded(px(999.))
            .border_1()
            .border_color(parts::border_subtle())
            .text_size(px(13.))
            .text_color(p.fg_primary)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                let mut set = strings(&this.rule[list]);
                if set.contains(&item) {
                    set.retain(|x| x != &item);
                } else {
                    set.push(item.clone());
                }
                this.rule[list] = json!(set);
                cx.notify();
            }))
            .child(
                div()
                    .size(px(14.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if on {
                        accent
                    } else {
                        parts::field_border_hover()
                    })
                    .when(on, |d| d.bg(accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(on, |d| {
                        d.child(Icon::new(L::Check).size(px(10.)).text_color(gpui::white()))
                    }),
            )
            .child(crate::ui::dir_text::auto_line(label))
    }
}

impl Render for RuleDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let ty = trigger_type(&self.rule).to_owned();
        let me = cx.entity().downgrade();
        let types: Vec<(String, String)> = TRIGGER_TYPES
            .iter()
            .map(|t| (t.to_string(), type_name(t)))
            .collect();
        let type_select = choice_select(
            &p,
            "rule-type",
            type_name(&ty),
            472.,
            types,
            move |v: String, window, cx| {
                let _ = me.update(cx, |this, cx| this.set_type(&v, window, cx));
            },
        );
        let trigger_fields: gpui::AnyElement = match ty.as_str() {
            "Keywords" => v_flex()
                .gap(px(12.))
                .child(area_field(&p, "rule-words", t("Words and phrases").into_owned(), &self.words, window, cx))
                .child(area_field(&p, "rule-allow", t("Always allowed").into_owned(), &self.allow, window, cx))
                .child(helper(&p, t("Arabic matches with or without hamza, tashkeel and tatweel, and ة / ه, ى / ي alike.").into_owned()))
                .into_any_element(),
            "MentionSpam" => field(&p, "rule-max", Some(t("Most mentions in one message").into_owned().into()), &self.max, None, window, cx).into_any_element(),
            "LinkSpam" => {
                let me = cx.entity().downgrade();
                let minutes = num(&self.rule["trigger"]["new_member_minutes"]) as u64;
                let choices: Vec<(u64, String)> = timeouts().into_iter().filter(|c| c.0 != 1).collect();
                let label = choices.iter().find(|c| c.0 == minutes).map(|c| c.1.clone()).unwrap_or_else(|| t("Off").into_owned());
                v_flex()
                    .gap(px(12.))
                    .child(labelled(
                        &p,
                        t("Links from members who joined less than").into_owned(),
                        choice_select(&p, "rule-new-members", label, 472., choices, move |v: u64, _, cx| {
                            let _ = me.update(cx, |this, cx| {
                                this.rule["trigger"]["new_member_minutes"] = if v == 0 { Value::Null } else { v.into() };
                                cx.notify();
                            });
                        }),
                    ))
                    .child(area_field(&p, "rule-domains", t("Allowed domains (optional)").into_owned(), &self.domains, window, cx))
                    .into_any_element()
            }
            _ => hrow()
                .gap(px(8.))
                .child(div().flex_1().child(field(&p, "rule-channels", Some(t("Same text in channels").into_owned().into()), &self.repeat_channels, None, window, cx)))
                .child(div().flex_1().child(field(&p, "rule-seconds", Some(t("Within seconds").into_owned().into()), &self.seconds, None, window, cx)))
                .into_any_element(),
        };
        let me = cx.entity().downgrade();
        let actions = action_selects(
            &p,
            "rule",
            &self.rule,
            &self.channels,
            move |change, _, cx| {
                let _ = me.update(cx, |this, cx| {
                    this.rule = change(this.rule.clone());
                    cx.notify();
                });
            },
        );
        let block = self.rule["actions"]["block"].as_bool().unwrap_or(false);
        let me = cx.entity().downgrade();
        let block_row = row("rule-block", t("Block the message").into_owned())
            .description(t("The member sees the rule's name as the reason.").into_owned())
            .control(parts::toggle(
                &p,
                "rule-block-on",
                block,
                move |on, _, cx| {
                    let _ = me.update(cx, |this, cx| {
                        this.rule["actions"]["block"] = on.into();
                        cx.notify();
                    });
                },
            ));
        let exempt_roles = strings(&self.rule["exempt_roles"]);
        let exempt_channels = strings(&self.rule["exempt_channels"]);
        let mut chips = hrow().flex_wrap().gap(px(8.));
        for (id, name) in self.roles.clone() {
            let on = exempt_roles.contains(&id);
            chips = chips.child(self.chip(
                &p,
                format!("rule-role-{id}"),
                name,
                on,
                "exempt_roles",
                id.clone(),
                cx,
            ));
        }
        for (id, name) in self.channels.clone() {
            let on = exempt_channels.contains(&id);
            chips = chips.child(self.chip(
                &p,
                format!("rule-channel-{id}"),
                format!("#{name}"),
                on,
                "exempt_channels",
                id.clone(),
                cx,
            ));
        }
        let problem = problem_text(&self.rule).or(self.error.clone());
        let blocked = draft_problem(&self.rule).is_some() || self.saving;
        let sub = |s: String| start(text(s, 12., 16., FontWeight::BOLD, p.fg_secondary).mt(px(8.)));
        v_flex()
            .w_full()
            .p(px(24.))
            .gap(px(12.))
            .child(dialog_title(
                &p,
                if self.is_new {
                    t("New rule")
                } else {
                    t("Edit rule")
                }
                .into_owned(),
            ))
            .child(field(
                &p,
                "rule-name",
                Some(t("Name").into_owned().into()),
                &self.name,
                Some(64),
                window,
                cx,
            ))
            .child(labelled(&p, t("Looks for").into_owned(), type_select))
            .child(trigger_fields)
            .child(sub(t("When it matches").into_owned()))
            .child(parts::untitled().row(block_row).render(&p))
            .child(actions)
            .child(sub(t("Not checked").into_owned()))
            .child(chips)
            .when_some(problem, |d, e| {
                d.child(start(text(e, 13., 18., FontWeight::NORMAL, p.fg_muted)))
            })
            .child(
                hrow()
                    .w_full()
                    .map(crate::ui::kit::justify_row_end)
                    .gap(px(8.))
                    .when(!self.is_new, |d| {
                        d.child(
                            parts::button(
                                &p,
                                "rule-delete",
                                t("Delete").into_owned(),
                                Variant::Danger,
                            )
                            .h(px(40.))
                            .min_w(px(100.))
                            .when(self.saving, |d| d.opacity(0.5))
                            .when(!self.saving, |d| {
                                d.on_click(
                                    cx.listener(|this, _, window, cx| this.ask_delete(window, cx)),
                                )
                            }),
                        )
                        .child(div().flex_1())
                    })
                    .child(
                        parts::button(&p, "rule-cancel", t("Cancel").into_owned(), Variant::Text)
                            .h(px(40.))
                            .min_w(px(100.))
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        parts::button(
                            &p,
                            "rule-save",
                            if self.saving {
                                t("Saving…")
                            } else {
                                t("Save")
                            }
                            .into_owned(),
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
