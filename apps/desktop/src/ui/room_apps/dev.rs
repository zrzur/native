//! Development builds only: made-up answers of the server, for pictures and
//! while the server's part is built. `room-app fake <case>` switches them on
//! (nothing is drawn from them before), `room-app fake off` off again.
//!
//! `room-app box`: the box "Activities"; `room-app start <n>`: a start card.
//! The boxes themselves are driven with `dlg …`, the tab with `room-app-tab …`.

use std::cell::RefCell;

use gpui::{App, Entity};
use serde_json::{Value, json};
use zrzur_core::room_app::{RoomAppList, RoomAppOwned};

use crate::state::AppState;

thread_local! {
    static CASE: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn on() -> bool {
    CASE.with_borrow(Option::is_some)
}

fn case() -> Option<String> {
    CASE.with_borrow(Clone::clone)
}

fn cards() -> Value {
    json!([
        {"app_id": "01KD0000000000000000000001", "name": "Draw & Guess", "developer": "Bird Games", "description": "One draws, the others guess.", "max_people": 8,
         "platforms": ["desktop", "phone"], "orientation": "any", "age": "all", "installed": true, "test": true,
         "permissions": [{"id": "voice.read", "reason": "The bird above your head sings while you speak."}, {"id": "presence.write", "reason": "Friends see that they can join you."}],
         "terms_of_service_url": "https://draw.example.com/terms", "privacy_policy_url": "https://draw.example.com/privacy"},
        {"app_id": "01KD0000000000000000000002", "name": "شطرنج", "developer": "ورشة سما", "description": "مباراة سريعة بين اثنين والبقية يشاهدون.", "max_people": 25,
         "platforms": ["desktop"], "orientation": "any", "age": "all", "installed": true, "permissions": []},
        {"app_id": "01KD0000000000000000000003", "name": "A Quiz with a Rather Long Name That Does Not Fit in One Line", "developer": "Studio with a long name", "description": "Forty questions about maps, birds and rivers, new ones every day.", "max_people": 99,
         "platforms": ["desktop"], "orientation": "any", "age": "16", "installed": true, "permissions": [{"id": "place.read", "reason": "The name of your room is the name of your team."}]}
    ])
}

pub(super) fn list() -> Option<RoomAppList> {
    let case = case()?;
    let v = match case.as_str() {
        "none" => json!({"enabled": true, "apps": []}),
        "runs" => json!({"enabled": true, "apps": cards(), "activity": {"_id": "S1", "kind": "app", "people": ["a", "b", "c"], "app": {"app_id": "01KD0000000000000000000002"}}}),
        _ => json!({"enabled": true, "apps": cards()}),
    };
    serde_json::from_value(v).ok()
}

/// The owner's activity: `none`, else its state (`draft`, `testing`, …)
pub(super) fn owned() -> Option<Option<RoomAppOwned>> {
    let case = case()?;
    if case == "none" {
        return Some(None);
    }
    let state = if ["draft", "testing", "review", "published", "paused", "stopped"].contains(&case.as_str()) { case.as_str() } else { "testing" };
    let draft = state == "draft";
    serde_json::from_value(json!({
        "app": {
            "state": if state == "stopped" { "paused" } else { state }, "stopped": state == "stopped",
            "developer": "Bird Games", "description": "One draws, the others guess.", "max_people": 8,
            "mappings": [{"prefix": "/", "target": "https://draw.example.com"}, {"prefix": "/api", "target": "https://api.example.com/v1"}],
            "test_target": "http://localhost:3000", "testers": [], "platforms": ["desktop", "phone"], "places": ["voice"], "orientation": "any", "age": "all",
            "permissions": [{"id": "voice.read", "reason": "The bird above your head sings while you speak."}],
            "verified_hosts": [], "revision": 3
        },
        "unproved_hosts": if draft { json!(["draw.example.com", "api.example.com"]) } else { json!([]) },
        "proof": "zrzur-verification=5f0c2f7f6b0e4b5da3f1c8e2a9d4b6c7e8f90123"
    }))
    .ok()
}

pub fn dev(state: &Entity<AppState>, arg: &str, cx: &mut App) {
    let (what, rest) = arg.split_once(' ').unwrap_or((arg, ""));
    let rest = rest.trim().to_owned();
    if what == "fake" {
        CASE.with_borrow_mut(|c| *c = (rest != "off").then_some(rest));
        return cx.refresh_windows();
    }
    if !on() {
        return log::warn!("room-app {what}: `room-app fake <case>` first");
    }
    let (st, what) = (state.clone(), what.to_owned());
    let Some(main) = crate::redraw::main_handle(cx) else { return };
    let _ = main.update(cx, |_, window, cx| match what.as_str() {
        "box" => super::open_picker(&st, "", window, cx),
        "start" => {
            let n = rest.parse().unwrap_or(0);
            if let Some(a) = list().and_then(|l| l.apps.into_iter().nth(n)) {
                super::start::open_card(&st, "", a, None, &[], None, window, cx);
            }
        }
        _ => log::warn!("room-app: {what}?"),
    });
}
