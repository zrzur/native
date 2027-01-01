//! (lane pages) What a server may do at its Wings level, ported from
//! `src/interface/perks`:
//!
//! | web                                  | here                          |
//! |--------------------------------------|-------------------------------|
//! | `serverPerks.ts` `perksOf`, `loadPerks`, `serverPerks`, `belowTop`, `limitOf`, `perkLocked`, `levelRequired` | [`perks_of`], [`load_perks`], [`server_perks`], [`ServerPerks::below_top`], [`ServerPerks::limit_of`], [`ServerPerks::locked`], [`level_required`] |
//! | `LevelLock.tsx` `LevelLock`, `LimitHint` | [`level_lock`], [`limit_hint`] |
//!
//! The limits come from `GET /servers/:id/perks`; no number is written in
//! the app.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use serde_json::Value;

use super::super::home_kit::{self as kit, hrow, tok};
use crate::state::{AppState, SettingsTarget};

/// `TOP_LEVEL`: the level that unlocks everything (proposal 0007).
pub const TOP_LEVEL: i64 = 3;

/// One limit: a switch, a number or a list of names.
#[derive(Clone, Debug, PartialEq)]
pub enum Limit {
    Switch(bool),
    Number(f64),
    Names(Vec<String>),
}

/// `ServerPerks` (the parts the app reads; the bought perks stay as sent).
#[derive(Clone, Debug, Default)]
pub struct ServerPerks {
    pub level: Option<i64>,
    pub limits: HashMap<String, Limit>,
    /// `chosen`, `active`, `catalog`, `wings` as the server sent them
    pub bought: Option<Value>,
}

impl ServerPerks {
    /// `belowTop`
    pub fn below_top(&self) -> bool {
        self.level.unwrap_or(TOP_LEVEL) < TOP_LEVEL
    }

    /// `limitOf`: the number (none when the server sent none) and whether a
    /// higher level may give more.
    pub fn limit_of(&self, key: &str) -> (Option<f64>, bool) {
        let max = match self.limits.get(key) {
            Some(Limit::Number(n)) => Some(*n),
            _ => None,
        };
        (max, self.below_top())
    }

    /// `perkLocked`: a switch that is off (false when unknown: the server decides).
    pub fn locked(&self, key: &str) -> bool {
        matches!(self.limits.get(key), Some(Limit::Switch(false)))
            || matches!(self.limits.get(key), Some(Limit::Number(n)) if *n == 0.)
    }
}

const NOT_LIMITS: [&str; 6] = [
    "level",
    "chosen",
    "active",
    "catalog",
    "wings",
    "supercharge",
];

/// `perksOf`: `{level, limits: {…}}` or the limits beside the level.
pub fn perks_of(raw: &Value) -> ServerPerks {
    let Some(value) = raw.as_object() else {
        return ServerPerks::default();
    };
    let source = value
        .get("limits")
        .and_then(Value::as_object)
        .unwrap_or(value);
    let mut limits = HashMap::new();
    for (key, item) in source {
        if NOT_LIMITS.contains(&key.as_str()) {
            continue;
        }
        let limit = match item {
            Value::Bool(b) => Limit::Switch(*b),
            Value::Number(n) => Limit::Number(n.as_f64().unwrap_or(0.)),
            Value::Array(a) => Limit::Names(
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect(),
            ),
            _ => continue,
        };
        limits.insert(key.clone(), limit);
    }
    let bought = (value.get("chosen").is_some_and(Value::is_array)
        || value.get("active").is_some_and(Value::is_array))
    .then(|| {
        let mut m = serde_json::Map::new();
        for k in ["chosen", "active", "catalog", "wings"] {
            if let Some(v) = value.get(k) {
                m.insert(k.to_owned(), v.clone());
            }
        }
        Value::Object(m)
    });
    ServerPerks {
        level: value.get("level").and_then(Value::as_i64),
        limits,
        bought,
    }
}

/// `levelRequired`: the level a refused request asked for.
pub fn level_required(error_type: Option<&Value>) -> Option<(i64, Option<String>)> {
    let v = error_type?;
    if v.get("type").and_then(Value::as_str) != Some("LevelRequired") {
        return None;
    }
    Some((
        v.get("level").and_then(Value::as_i64).unwrap_or(TOP_LEVEL),
        v.get("feature").and_then(Value::as_str).map(str::to_owned),
    ))
}

/// The cache of every server's perks (the web's module signals).
#[derive(Default)]
pub struct PerksCache {
    pub perks: HashMap<String, ServerPerks>,
    asked: HashSet<String>,
}

struct Shared(Entity<PerksCache>);
impl gpui::Global for Shared {}

/// The one perks cache of the app; observe it to redraw when perks arrive.
pub fn perks_cache(cx: &mut App) -> Entity<PerksCache> {
    if let Some(s) = cx.try_global::<Shared>() {
        return s.0.clone();
    }
    let e = cx.new(|_| PerksCache::default());
    cx.set_global(Shared(e.clone()));
    e
}

/// `keepPerks`
pub fn keep_perks(server: &str, perks: ServerPerks, cx: &mut App) {
    let cache = perks_cache(cx);
    cache.update(cx, |c, cx| {
        c.asked.insert(server.to_owned());
        c.perks.insert(server.to_owned(), perks);
        cx.notify();
    });
}

/// `loadPerks`: once per server (again with `force`).
pub fn load_perks(state: &Entity<AppState>, server: &str, force: bool, cx: &mut App) {
    let cache = perks_cache(cx);
    if cache.read(cx).asked.contains(server) && !force {
        return;
    }
    // before the sign-in nothing is asked, so the next draw asks again
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    cache.update(cx, |c, _| {
        c.asked.insert(server.to_owned());
    });
    let sv = server.to_owned();
    let id = server.to_owned();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let r = crate::runtime::run(async move { api.server_perks::<Value>(&id).await }).await;
        let _ = cx.update(|cx| match r {
            Ok(Ok(v)) => keep_perks(&sv, perks_of(&v), cx),
            _ => {
                let cache = perks_cache(cx);
                cache.update(cx, |c, _| {
                    c.asked.remove(&sv);
                });
            }
        });
    })
    .detach();
}

/// `serverPerks`: empty until loaded, or when the server sends none.
pub fn server_perks(state: &Entity<AppState>, server: &str, cx: &mut App) -> ServerPerks {
    load_perks(state, server, false, cx);
    perks_cache(cx)
        .read(cx)
        .perks
        .get(server)
        .cloned()
        .unwrap_or_default()
}

/// `LevelLock`: a small "Level 3" lock; it opens the server's Wings page
/// (or `on_open`, inside Settings).
pub fn level_lock(
    state: &Entity<AppState>,
    server: Option<String>,
    level: Option<i64>,
    on_open: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
) -> AnyElement {
    let level = level.unwrap_or(TOP_LEVEL);
    let st = state.clone();
    let id = SharedString::from(format!("level-lock-{}", server.as_deref().unwrap_or("")));
    hrow()
        .id(id)
        .flex_none()
        .items_center()
        .gap(px(4.))
        .min_h(px(20.))
        .px(px(6.))
        .border_1()
        .border_color(tok::border_subtle())
        .rounded(px(999.))
        .bg(tok::bg_input())
        .text_color(tok::fg_secondary())
        .text_size(px(11.))
        .font_weight(FontWeight(650.))
        .line_height(px(16.))
        .cursor_pointer()
        .hover(|d| d.text_color(tok::fg_primary()))
        .tooltip({
            let text = crate::ui::tf("Needs a server at level {0}. Open Wings", &[level.into()]);
            move |window, cx| crate::ui::kit::tooltip::tooltip(text.clone())(window, cx)
        })
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            if let Some(f) = &on_open {
                return f(window, cx);
            }
            if let Some(server) = server.clone() {
                st.update(cx, |s, cx| {
                    s.open_settings(
                        SettingsTarget::Server {
                            server,
                            page: "wings".into(),
                        },
                        cx,
                    )
                });
            }
        })
        .child(kit::icon("lock-simple", 12., tok::fg_secondary()))
        .child(crate::ui::dir_text::says_line(crate::ui::tf(
            "Level {0}",
            &[level.into()],
        )))
        .into_any_element()
}

/// `LimitHint`: "Up to 5" and, below level 3, the lock; nothing when the
/// server sent no limit.
pub fn limit_hint(
    state: &Entity<AppState>,
    max: Option<f64>,
    raised: bool,
    server: Option<String>,
    on_open: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
) -> Option<AnyElement> {
    let max = max?;
    let number = if max.fract() == 0. {
        format!("{}", max as i64)
    } else {
        format!("{max}")
    };
    Some(
        hrow()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(tok::fg_secondary())
            .child(div().child(crate::ui::dir_text::says_line(crate::ui::tf(
                "Up to {0}",
                &[number.as_str().into()],
            ))))
            .when(raised, |d| {
                d.child(level_lock(state, server, None, on_open))
            })
            .into_any_element(),
    )
}
