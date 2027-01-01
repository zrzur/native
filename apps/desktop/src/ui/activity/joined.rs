//! What the box "Activities" (`ui/room_apps`) needs of our own ones: one box
//! and one button for them and for the activities of bots.

use super::*;

/// Our own may run in this room: the host, the server and the system have it
pub fn may_run(s: &AppState, channel: &str) -> bool {
    supported()
        && s.config
            .as_ref()
            .is_some_and(|c| c.feature("room_activities"))
        && match s.store.channels.get(channel) {
            Some(zrzur_core::models::Channel::TextChannel { server, voice, .. }) => {
                zrzur_core::room_activity::enabled_in(server)
                    && (voice.is_some() || chat::may_be_here(s, channel))
            }
            _ => chat::may_be_here(s, channel),
        }
        && !crate::ui::voice::stage::is_stage(s, channel)
}

/// Those the server offers in this room; `None`: not asked yet
pub fn offers(channel: &str) -> Option<Vec<Kind>> {
    ui(|u| {
        u.available
            .get(channel)
            .map(|a| a.iter().copied().filter(|k| *k != Kind::App).collect())
    })
}

/// What runs in the room: a bot's id (or `watch`, `draw`), the session, how
/// many people
pub fn running(channel: &str) -> Option<(String, String, usize)> {
    ui(|u| {
        let a = u.rooms.get(channel)?;
        let which = a
            .app
            .as_ref()
            .filter(|_| a.kind == Kind::App)
            .map_or(a.kind.path(), |app| &app.app_id);
        Some((which.to_owned(), a.id.clone(), a.people.len()))
    })
}

/// The test version of this app that runs in the room: its session, and how
/// many are in it. Only its owner and testers have it.
pub fn testing(room: &str, app: &str) -> Option<(String, usize)> {
    trial::running(room, app)
}

/// The server's list of those in this room
pub fn learn_testing(state: &Entity<AppState>, room: &str, list: Vec<RoomActivity>, cx: &mut App) {
    trial::take(state, room, list, cx);
}

/// The activity the person is in, and as whom; another start of the same one
/// is not the same
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Here {
    turn: u64,
    me: String,
    pub room: String,
    pub session: String,
    /// it is the test version beside the published one
    pub test: bool,
}

pub fn here(state: &Entity<AppState>, cx: &App) -> Option<Here> {
    let me = state.read(cx).store.me.clone()?;
    ui(|u| {
        u.session.as_ref().map(|s| Here {
            turn: u.turn,
            me,
            room: s.channel.clone(),
            session: s.id.clone(),
            test: s.test.is_some(),
        })
    })
}

/// The server took the person into an activity again (it does with every
/// answer to a question). `Leave`: there is no page for it here any more.
#[derive(Debug, PartialEq, Eq)]
pub enum After {
    Same,
    /// in one of that room once more: that one stays
    Again,
    Leave,
}

pub fn after(was: &Here, now: Option<&Here>) -> After {
    match now {
        Some(n) if n == was => After::Same,
        Some(n) if n.room == was.room && n.me == was.me => After::Again,
        _ => After::Leave,
    }
}

/// You are in an activity of the call; one of a chat is nothing to its
/// buttons
pub fn inside() -> bool {
    ui(|u| u.session.as_ref().is_some_and(|s| !s.chat))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_stays_in_without_a_page() {
        let was = Here {
            turn: 3,
            me: "lina".into(),
            room: "R".into(),
            session: "S".into(),
            test: false,
        };
        assert_eq!(after(&was, Some(&was)), After::Same);
        assert_eq!(after(&was, None), After::Leave, "left or closed meanwhile");
        assert_eq!(
            after(
                &was,
                Some(&Here {
                    turn: 4,
                    ..was.clone()
                })
            ),
            After::Again,
            "left and came back"
        );
        assert_eq!(
            after(
                &was,
                Some(&Here {
                    turn: 4,
                    room: "R2".into(),
                    ..was.clone()
                })
            ),
            After::Leave
        );
        assert_eq!(
            after(
                &was,
                Some(&Here {
                    turn: 4,
                    me: "omar".into(),
                    ..was.clone()
                })
            ),
            After::Leave,
            "another account"
        );
    }
}
