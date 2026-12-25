//! What the box "Activities" (`ui/room_apps`) needs of our own ones: one box
//! and one button for them and for the activities of bots.

use super::*;

/// Our own may run in this room: the host, the server and the system have it
pub fn may_run(s: &AppState, channel: &str) -> bool {
    supported()
        && s.config.as_ref().is_some_and(|c| c.feature("room_activities"))
        && match s.store.channels.get(channel) {
            Some(zrzur_core::models::Channel::TextChannel { server, .. }) => zrzur_core::room_activity::enabled_in(server),
            _ => false,
        }
        && !crate::ui::voice::stage::is_stage(s, channel)
}

/// Those the server offers in this room; `None`: not asked yet
pub fn offers(channel: &str) -> Option<Vec<Kind>> {
    ui(|u| u.available.get(channel).map(|a| a.iter().copied().filter(|k| *k != Kind::App).collect()))
}

/// What runs in the room: a bot's id (or `watch`, `draw`), the session, how
/// many people
pub fn running(channel: &str) -> Option<(String, String, usize)> {
    ui(|u| {
        let a = u.rooms.get(channel)?;
        let which = a.app.as_ref().filter(|_| a.kind == Kind::App).map_or(a.kind.path(), |app| &app.app_id);
        Some((which.to_owned(), a.id.clone(), a.people.len()))
    })
}

/// You are in an activity
pub fn inside() -> bool {
    ui(|u| u.session.is_some())
}

/// An answer the box asked for itself
pub fn learn(state: &Entity<AppState>, channel: &str, info: RoomActivityInfo, took: u64, cx: &mut App) {
    take(state, channel, info, took, cx);
}
