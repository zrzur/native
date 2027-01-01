//! The test version of a published activity (proposal 0072): its owner and
//! testers can open what comes next beside the one everybody has. It is a
//! session of its own. The server tells nobody else about it; here it is kept
//! apart from what runs in the room, by room and app.

use super::*;

/// Which one of a room: everybody's (`None`), or the test version of this app
pub(super) type Slot<'a> = Option<&'a str>;

type Rooms = HashMap<String, RoomActivity>;
type Tests = HashMap<String, Vec<RoomActivity>>;

pub(super) fn at<'a>(u: &'a Ui, room: &str, slot: Slot) -> Option<&'a RoomActivity> {
    of(&u.rooms, &u.tests, room, slot)
}

/// [`at`], where the session is being changed
pub(super) fn of<'a>(
    rooms: &'a Rooms,
    tests: &'a Tests,
    room: &str,
    slot: Slot,
) -> Option<&'a RoomActivity> {
    match slot {
        None => rooms.get(room),
        Some(app) => tests.get(room)?.iter().find(|a| is_of(a, app)),
    }
}

fn is_of(a: &RoomActivity, app: &str) -> bool {
    a.app.as_ref().is_some_and(|x| x.app_id == app)
}

/// Puts it there unless it is older than what is known; `None`: over
pub(super) fn put(u: &mut Ui, room: &str, slot: Slot, a: Option<RoomActivity>) {
    if a.as_ref().is_some_and(|a| !newer(at(u, room, slot), a)) {
        return;
    }
    match (slot, a) {
        (None, Some(a)) => drop(u.rooms.insert(room.to_owned(), a)),
        (None, None) => drop(u.rooms.remove(room)),
        (Some(app), a) => {
            let l = u.tests.entry(room.to_owned()).or_default();
            match (l.iter_mut().find(|x| is_of(x, app)), a) {
                (Some(old), Some(a)) => *old = a,
                (None, Some(a)) => l.push(a),
                (_, None) => l.retain(|x| !is_of(x, app)),
            }
            if l.is_empty() {
                u.tests.remove(room);
            }
        }
    }
}

/// You are in this one
pub(super) fn sits(u: &Ui, room: &str, slot: Slot) -> bool {
    u.session
        .as_ref()
        .is_some_and(|s| s.channel == room && s.test.as_deref() == slot)
}

/// What a room shows this person: the one they are in, else everybody's, else
/// a test version they may join
pub(super) fn near<'a>(u: &'a Ui, room: &str) -> Option<&'a RoomActivity> {
    if u.session.as_ref().is_some_and(|s| s.channel == room) {
        return mine(u);
    }
    all(u, room).next()
}

/// All that run there and this person may know of, everybody's first
pub(super) fn all<'a>(u: &'a Ui, room: &str) -> impl Iterator<Item = &'a RoomActivity> {
    u.rooms
        .get(room)
        .into_iter()
        .chain(u.tests.get(room).into_iter().flatten())
}

/// The app, if this session is a test version beside the published one
pub(super) fn slot_of(u: &Ui, room: &str, session: &str) -> Option<String> {
    let a = u.tests.get(room)?.iter().find(|a| a.id == session)?;
    a.app.as_ref().map(|x| x.app_id.clone())
}

/// The whole list, as the server answered for this room
pub(super) fn take(state: &Entity<AppState>, room: &str, list: Vec<RoomActivity>, cx: &mut App) {
    let me = state.read(cx).store.me.clone().unwrap_or_default();
    for app in ui(|u| missing(u, room, &list)) {
        apply(state, room, Some(&app), None, cx);
    }
    for a in list {
        let Some(app) = a.app.as_ref().map(|x| x.app_id.clone()) else {
            continue;
        };
        if !too_short(&a, room, Some(&app), &me) {
            apply(state, room, Some(&app), Some(a), cx);
        }
    }
}

/// Known here, and not in the server's list any more
fn missing(u: &Ui, room: &str, list: &[RoomActivity]) -> Vec<String> {
    let ids = u
        .tests
        .get(room)
        .into_iter()
        .flatten()
        .filter_map(|a| a.app.as_ref())
        .map(|x| x.app_id.clone());
    ids.filter(|app| !list.iter().any(|a| is_of(a, app)))
        .collect()
}

/// The test version of this app that runs in the room: its session, and how
/// many are in it
pub fn running(room: &str, app: &str) -> Option<(String, usize)> {
    ui(|u| at(u, room, Some(app)).map(|a| (a.id.clone(), a.people.len())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(id: &str, app: &str, revision: u64, people: &[&str]) -> RoomActivity {
        serde_json::from_value(json!({"_id": id, "kind": "app", "host": "u", "people": people, "revision": revision,
            "app": {"app_id": app, "name": app, "developer": "S", "server": "s", "max_people": 4, "test": id.starts_with('T')}}))
        .unwrap()
    }

    #[test]
    fn it_stands_beside_the_one_everybody_has() {
        let mut u = Ui::default();
        put(&mut u, "R", None, Some(runs("P", "A", 1, &["omar"])));
        put(&mut u, "R", Some("A"), Some(runs("T1", "A", 5, &["lina"])));
        put(&mut u, "R", Some("B"), Some(runs("T2", "B", 1, &["sami"])));
        assert_eq!(
            all(&u, "R").map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["P", "T1", "T2"]
        );
        assert_eq!(near(&u, "R").unwrap().id, "P", "everybody's comes first");
        // news of one change nothing about the other, older news nothing at all
        put(&mut u, "R", None, Some(runs("P", "A", 2, &[])));
        put(&mut u, "R", Some("A"), Some(runs("T1", "A", 4, &[])));
        assert_eq!(
            (
                at(&u, "R", None).unwrap().revision,
                at(&u, "R", Some("A")).unwrap().revision
            ),
            (2, 5)
        );
        // over, one by one
        put(&mut u, "R", None, None);
        assert_eq!(near(&u, "R").unwrap().id, "T1");
        assert_eq!(
            (
                slot_of(&u, "R", "T2"),
                slot_of(&u, "R", "P"),
                slot_of(&u, "Q", "T2")
            ),
            (Some("B".into()), None, None)
        );
        put(&mut u, "R", Some("A"), None);
        put(&mut u, "R", Some("B"), None);
        assert!(near(&u, "R").is_none() && u.tests.is_empty());
    }

    #[test]
    fn a_list_without_it_ends_it() {
        let mut u = Ui::default();
        put(&mut u, "R", Some("A"), Some(runs("T1", "A", 1, &[])));
        put(&mut u, "R", Some("B"), Some(runs("T2", "B", 1, &[])));
        assert_eq!(missing(&u, "R", &[runs("T2", "B", 1, &[])]), ["A"]);
        assert_eq!(
            missing(&u, "R", &[runs("T9", "A", 1, &[]), runs("T2", "B", 1, &[])]),
            Vec::<String>::new(),
            "another session of it takes its place"
        );
        assert!(missing(&u, "Q", &[]).is_empty());
    }
}
