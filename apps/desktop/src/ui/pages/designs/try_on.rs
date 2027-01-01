//! (lane pagesx) `src/interface/designs/TryOn.tsx`: what you are trying on,
//! kept for the whole of Designs. Every tile changes the same draft; nothing
//! reaches your profile until you save (the dock's Save).

use std::cell::Cell;

use gpui::{Context, Pixels, Point};
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::super::super::home_kit as kit;
use super::Page;
use super::data;

/// The draft and how saving went (`createTryOn`).
#[derive(Default)]
pub struct TryOn {
    /// what you try on; `None`: your style as saved
    pub draft: Option<Value>,
    pub saving: bool,
    /// the style before the last save (`saved`, for Undo)
    pub saved: Option<Value>,
    pub error: Option<String>,
    /// the name of the last design put on
    pub last_name: Option<String>,
}

thread_local! {
    /// where the last tap on a tile was (for the flight to the dock)
    static TAPPED: Cell<Option<Point<Pixels>>> = const { Cell::new(None) };
}

/// A tile was tapped here: if the tap puts something on, a copy flies from
/// here to you in the dock (`flyToDock`).
pub fn tapped_at(at: Point<Pixels>) {
    TAPPED.with(|c| c.set(Some(at)));
}

const KEYS: [&str; 8] = [
    "theme",
    "name_font",
    "name_colour",
    "name_effect",
    "decoration",
    "nameplate",
    "effect",
    "profile_frame",
];

/// `sameStyle`: whether two styles show the same thing.
pub fn same_style(a: &Value, b: &Value) -> bool {
    let norm = |v: Option<&Value>, key: &str| -> Value {
        match v {
            None | Some(Value::Null) => {
                if key == "name_font" {
                    json!("default")
                } else if matches!(key, "theme" | "name_colour") {
                    json!([])
                } else {
                    json!("")
                }
            }
            Some(v) => v.clone(),
        }
    };
    KEYS.iter()
        .all(|k| norm(a.get(*k), k) == norm(b.get(*k), k))
}

impl Page {
    /// Your style as the server has it (`current`).
    pub(super) fn current(&self) -> Value {
        self.style.clone().unwrap_or_else(|| json!({}))
    }

    /// `changed`
    pub(super) fn try_on_changed(&self) -> bool {
        self.try_on
            .draft
            .as_ref()
            .is_some_and(|d| !same_style(d, &self.current()))
    }

    /// A tap: on, or off again when it is already on (`toggle`).
    pub(super) fn try_on_toggle(
        &mut self,
        wear: Value,
        name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let shown = self.style();
        let on = data::is_on(&shown, &wear);
        self.try_on.error = None;
        self.try_on.saved = None;
        self.try_on.draft = Some(data::toggled(&shown, &wear));
        self.try_on.last_name = if on { None } else { name };
        let from = TAPPED.with(|c| c.take());
        if !on && let Some(at) = from {
            super::dock::fly(at, cx);
        }
        cx.notify();
    }

    /// `reset`
    pub(super) fn try_on_reset(&mut self, cx: &mut Context<Self>) {
        self.try_on.draft = None;
        self.try_on.error = None;
        self.try_on.last_name = None;
        cx.notify();
    }

    fn send_style(&mut self, next: Value, before: Option<Value>, cx: &mut Context<Self>) {
        self.try_on.saving = true;
        self.try_on.error = None;
        cx.notify();
        let body = json!({ "style": data::sendable(&next) });
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.edit_me_json(body).await },
            move |this: &mut Self, r, cx| {
                this.try_on.saving = false;
                match r {
                    Ok(user) => {
                        this.style = Some(
                            user.get("style")
                                .cloned()
                                .filter(Value::is_object)
                                .unwrap_or(next),
                        );
                        this.try_on.draft = None;
                        this.try_on.saved = before;
                        this.try_on.last_name = None;
                    }
                    Err(e) => this.try_on.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `save`
    pub(super) fn try_on_save(&mut self, cx: &mut Context<Self>) {
        if self.try_on.saving || !self.try_on_changed() {
            return;
        }
        let next = self.style();
        let before = self.current();
        self.send_style(next, Some(before), cx);
    }

    /// `undo`: back to the style before the last save.
    pub(super) fn try_on_undo(&mut self, cx: &mut Context<Self>) {
        let Some(before) = self.try_on.saved.take() else {
            return;
        };
        self.try_on.draft = Some(before.clone());
        self.send_style(before, None, cx);
    }

    /// `parts`: the pieces you have on, each in words.
    #[allow(dead_code)]
    pub(super) fn try_on_parts(&self) -> Vec<String> {
        let style = self.style();
        let mut list = Vec::new();
        let str_of = |k: &str| {
            style
                .get(k)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        };
        if str_of("decoration").is_some() {
            list.push(t("Community decoration").into_owned());
        }
        if let Some(theme) = style
            .get("theme")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
        {
            let preset = data::THEME_PRESETS.iter().find(|(_, c)| {
                theme.len() == 2
                    && theme[0] == json!(data::hex(c[0]))
                    && theme[1] == json!(data::hex(c[1]))
            });
            list.push(
                preset
                    .map(|(id, _)| data::theme_label(id))
                    .unwrap_or_else(|| t("Own colours").into_owned()),
            );
        }
        if let Some(f) = str_of("name_font").filter(|f| *f != "default") {
            list.push(data::font_label(f));
        }
        if let Some(c) = style
            .get("name_colour")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
        {
            list.push(
                if c.len() == 2 {
                    t("Gradient name")
                } else {
                    t("Coloured name")
                }
                .into_owned(),
            );
        }
        list
    }
}
