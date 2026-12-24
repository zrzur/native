//! Where this part and the page's part (`ui/activity`) meet. Until both are
//! in one branch the functions here are empty; nothing else has to change.

use gpui::{App, Entity, Window};
use zrzur_core::room_app::{RoomAppCard, RoomAppOpened};

use crate::state::AppState;

/// The person is in: open the page in this voice room. Called only from the
/// person's own press on Play or Join. `opened.open` is good once and for
/// half a minute; neither it nor the token goes into a log.
pub fn open_room_app(_state: &Entity<AppState>, room: &str, app: &RoomAppCard, _opened: RoomAppOpened, _window: &mut Window, _cx: &mut App) {
    // MERGE: crate::ui::activity opens `opened.open` for `app` here
    log::warn!("room app {} in {room}: this build has no page part", app.app_id);
}

/// An activity of our own (watch together, draw and guess) in the same box
pub struct Own {
    pub id: &'static str,
    pub sign: &'static str,
    pub name: String,
    pub line: String,
}

/// MERGE: what `ui/activity` offers in this room
pub fn own_activities(_room: &str) -> Vec<Own> {
    vec![]
}

/// MERGE: joins or starts one of our own
pub fn start_own(_state: &Entity<AppState>, _room: &str, _id: &str, _cx: &mut App) {}
