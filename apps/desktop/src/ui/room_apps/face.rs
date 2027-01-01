//! The name and picture of a bot's activity by its id, for a place that only
//! has the id (an invite in a chat). They come from the server alone, never
//! from the message: what runs in a room says them, and a room's list is
//! asked for once when nothing else did.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use gpui::{AnyElement, App, Entity};
use serde_json::Value;
use zrzur_core::room_activity::RoomActivityApp;

use super::{room_allows, small_cover};
use crate::state::AppState;
use crate::theme::Palette;

#[derive(Default)]
struct Faces {
    known: HashMap<String, (String, Option<Value>)>,
    /// rooms whose list was asked for since the connection stands
    asked: HashSet<String>,
}

thread_local! {
    static FACES: RefCell<Faces> = RefCell::default();
}

/// What runs somewhere says who it is
pub fn learn(app: &RoomActivityApp) {
    if !app.name.is_empty() {
        FACES.with(|f| {
            f.borrow_mut()
                .known
                .insert(app.app_id.clone(), (app.name.clone(), app.cover.clone()))
        });
    }
}

/// A new connection (maybe another account)
pub fn forget() {
    FACES.with(|f| *f.borrow_mut() = Faces::default());
}

/// Name and small picture; `None` while they are not known, or when this
/// person may not open it there
pub fn of(
    state: &Entity<AppState>,
    room: &str,
    app: &str,
    p: &Palette,
    cx: &App,
) -> Option<(String, AnyElement)> {
    let s = state.read(cx);
    if let Some((name, cover)) = FACES.with(|f| f.borrow().known.get(app).cloned()) {
        return Some((name, small_cover(s, cover.as_ref(), app, p)));
    }
    if room_allows(s, room)
        && let Some(api) = s.api.clone()
        && FACES.with(|f| f.borrow_mut().asked.insert(room.to_owned()))
    {
        let room = room.to_owned();
        cx.spawn(async move |cx: &mut gpui::AsyncApp| {
            let Ok(Ok(list)) = crate::runtime::run(async move { api.room_apps(&room).await }).await
            else {
                return;
            };
            FACES.with(|f| {
                f.borrow_mut()
                    .known
                    .extend(list.apps.into_iter().map(|a| (a.app_id, (a.name, a.cover))))
            });
            let _ = cx.update(|cx| cx.refresh_windows());
        })
        .detach();
    }
    None
}
