//! Development builds only: made-up answers of the server, for pictures and
//! while the server's part is built. `room-app fake <case>` switches them on
//! (nothing is drawn from them before), `room-app fake off` off again.
//!
//! `room-app fake file <path>`: the shelf's answer from a file, with real files
//! of the server in it.
//!
//! `room-app box`: the box "Activities"; `room-app start <n>`: a start card.
//! The boxes themselves are driven with `dlg …`, the tab with `room-app-tab …`.

use std::cell::RefCell;

use gpui::{App, Entity};
use serde_json::{Value, json};
use zrzur_core::room_app::{RoomAppList, RoomAppOwned, RoomAppShelf};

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
         "kind": "drawing", "tags": ["drawing", "party", "quick"], "min_people": 2, "colour": "#dc6b07", "purchases": true,
         "permissions": [{"id": "voice.read", "reason": "The bird above your head sings while you speak."}, {"id": "presence.write", "reason": "Friends see that they can join you."}],
         "terms_of_service_url": "https://draw.example.com/terms", "privacy_policy_url": "https://draw.example.com/privacy", "support_url": "https://draw.example.com/help"},
        {"app_id": "01KD0000000000000000000002", "name": "شطرنج", "developer": "ورشة سما", "description": "مباراة سريعة بين اثنين والبقية يشاهدون.", "max_people": 25,
         "platforms": ["desktop"], "orientation": "any", "age": "all", "installed": true, "kind": "board", "tags": ["board", "strategy", "versus"], "colour": "#7ea4ac", "permissions": []},
        {"app_id": "01KD0000000000000000000003", "name": "A Quiz with a Rather Long Name That Does Not Fit in One Line", "developer": "Studio with a long name", "description": "Forty questions about maps, birds and rivers, new ones every day.", "max_people": 99,
         "platforms": ["desktop"], "orientation": "any", "age": "16", "installed": true, "permissions": [{"id": "place.read", "reason": "The name of your room is the name of your team."}]}
    ])
}

/// What the shelf asks for
pub(super) fn shelf() -> Option<RoomAppShelf> {
    let case = case()?;
    if let Some(path) = case.strip_prefix("file ") {
        return std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .or_else(|| Some(RoomAppShelf::default()));
    }
    let mut s = super::plan::from_list(list()?);
    if !s.apps.is_empty() || !s.testing.is_empty() {
        s.ours = vec!["watch".into(), "draw".into()];
        s.ads = serde_json::from_value(json!([
            {"_id": "AD1", "kind": "activity", "advertiser": "ورشة سما", "app": cards()[1]},
            {"_id": "AD2", "kind": "outside", "advertiser": "Example Studio GmbH", "payer": "Example Media Ltd", "name": "Night Owls", "line": "Build a nest before the storm.",
             "text": "Gather twigs by day and keep the nest warm at night. Up to four owls share one tree, and every storm takes something away. Whoever still sits on a branch in the morning tells the story.",
             "colour": "#3b2a6f", "tags": ["strategy", "co_op"], "age": "16", "shop": "steam", "url": "https://store.example.com/app/1", "host": "store.example.com"},
            {"_id": "AD3", "kind": "outside", "advertiser": "Nest Ltd", "name": "Feather Fair", "line": "A weekend of small games.", "shop": "website", "url": "https://fair.example.com/", "host": "fair.example.com"}
        ]))
        .unwrap_or_default();
    }
    Some(s)
}

pub(super) fn list() -> Option<RoomAppList> {
    let case = case()?;
    let v = match case.as_str() {
        "none" => json!({"enabled": true, "apps": []}),
        "runs" => {
            json!({"enabled": true, "apps": cards(), "activity": {"_id": "S1", "kind": "app", "people": ["a", "b", "c"], "app": {"app_id": "01KD0000000000000000000002"}}})
        }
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
    let state = if [
        "draft",
        "testing",
        "review",
        "published",
        "paused",
        "stopped",
    ]
    .contains(&case.as_str())
    {
        case.as_str()
    } else {
        "testing"
    };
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

/// Two activities this person allowed something
pub fn allowed() -> Vec<zrzur_core::room_app::RoomAppAllowed> {
    serde_json::from_value(json!([
        {"app_id": "01KD0000000000000000000001", "name": "Draw & Guess", "developer": "Bird Games", "allowed": ["voice.read", "presence.write"], "signed_in": ["identify"], "at": 1},
        {"app_id": "01KD0000000000000000000002", "name": "شطرنج", "developer": "Sam", "allowed": [], "at": 1},
    ]))
    .unwrap_or_default()
}

/// A list of commands with one that opens the made-up activity, and one of a
/// type no version knows
pub fn with_entry(mut v: Value) -> Value {
    if !on() {
        return v;
    }
    let app = "01KD0000000000000000000001";
    let c = |id: &str, kind: &str, name: &str| json!({"_id": id, "application_id": app, "type": kind, "name": name, "description": "Open Draw & Guess in your voice room", "version": "1"});
    let list = if v.is_array() {
        v.as_array_mut()
    } else {
        v["commands"].as_array_mut()
    };
    if let Some(l) = list {
        l.push(c("01KD00000000000000000000E1", "EntryPoint", "play"));
        l.push(c("01KD00000000000000000000E2", "Newer", "broken"));
    }
    if let Some(a) = v.get_mut("applications").and_then(Value::as_array_mut) {
        a.push(json!({"_id": app, "username": "drawguess", "display_name": "Draw & Guess"}));
    }
    v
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
    let Some(main) = crate::redraw::main_handle(cx) else {
        return;
    };
    let _ = main.update(cx, |_, window, cx| match what.as_str() {
        "box" => {
            // of a server: as in one of its rooms
            let room = st
                .read(cx)
                .store
                .servers
                .get(&rest)
                .and_then(|v| v.channels.first().cloned())
                .unwrap_or_default();
            super::open_shelf(&st, &room, window, cx)
        }
        "launch" => super::launch(&st, &rest, cx),
        "press" => crate::ui::interactions::dev_launch(
            &st,
            "01KD0000000000000000000001",
            rest != "others",
            cx,
        ),
        "start" => {
            let n = rest.parse().unwrap_or(0);
            if let Some(a) = list().and_then(|l| l.apps.into_iter().nth(n)) {
                super::start::open_card(&st, "", a, None, &[], None, window, cx);
            }
        }
        _ => log::warn!("room-app: {what}?"),
    });
}
