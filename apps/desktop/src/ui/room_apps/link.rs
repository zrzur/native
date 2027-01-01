//! Where this part and the page's part (`ui/activity`) meet: the start card
//! hands over what opens the page, and the box holds our own activities too.

use gpui::{App, Entity, Window};
use zrzur_core::room_activity::{RoomActivity, RoomActivityKind as Kind};
use zrzur_core::room_app::{RoomAppCard, RoomAppOpened};
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::activity;

/// Once at the start: "Join" on a bot's activity that runs in the room
/// brings its start card
pub fn connect() {
    activity::set_start_card(|state, room, app, test, cx| {
        super::launch::launch_in(state, room, app, test, cx)
    });
    activity::set_permission_box(super::ask::ask);
    activity::set_sign_in_box(super::sign_in::ask);
}

/// The person is in: open the page in this room or chat. Called only from the
/// person's own press on Play or Join. `opened.open` is good once and for
/// half a minute; neither it nor the token goes into a log.
pub fn open_room_app(
    state: &Entity<AppState>,
    room: &str,
    app: &RoomAppCard,
    opened: RoomAppOpened,
    custom: Option<String>,
    _window: &mut Window,
    cx: &mut App,
) {
    let Some(opened) = handed_over(opened, app.beside(), custom) else {
        log::warn!(
            "room app {}: an answer this version cannot read",
            app.app_id
        );
        crate::ui::kit::snackbar::notify(t("Something went wrong.").into_owned(), cx);
        return;
    };
    // not inside this press: the page's part asks the window for its handle,
    // which it does not give while it handles the press
    let (st, room) = (state.clone(), room.to_owned());
    cx.defer(move |cx| activity::open_app(&st, &room, opened, cx));
}

fn handed_over(
    o: RoomAppOpened,
    test: bool,
    custom: Option<String>,
) -> Option<activity::OpenedApp> {
    let activity: RoomActivity = serde_json::from_value(o.session)
        .ok()
        .filter(|a: &RoomActivity| a.kind == Kind::App && a.app.is_some())?;
    // only what there is: a page looks whether the field is there
    let launch = [("custom_id", custom), ("referrer_id", o.referrer_id)]
        .into_iter()
        .filter_map(|(k, v)| Some((k.to_owned(), v?.into())))
        .collect::<serde_json::Map<_, _>>()
        .into();
    let allowed = o
        .allowed
        .iter()
        .filter_map(|p| serde_json::to_value(p).ok()?.as_str().map(str::to_owned))
        .collect();
    Some(activity::OpenedApp {
        activity,
        test,
        open: o.open,
        launch_token: o.launch_token,
        person: o.person,
        referrer: o.referrer,
        launch,
        allowed,
    })
}

/// An activity of our own (watch together, draw and guess) in the same box
pub struct Own {
    pub kind: Kind,
    pub id: &'static str,
    pub sign: &'static str,
    pub name: String,
    pub line: String,
    /// for a card with room for one line
    pub short: String,
}

/// What "Watch together" is, and who sees the person's address
pub fn watch_line() -> String {
    t("One video at the same moment for everyone in it. YouTube sees your internet address, as on its own site. Not end-to-end encrypted.").into_owned()
}

/// What there is to say about them
pub fn own_of(kinds: &[Kind]) -> Vec<Own> {
    let own = |kind: &Kind| {
        let (sign, name, line, short) = match kind {
            Kind::Watch => (
                "play",
                t("Watch together"),
                watch_line(),
                t("One video for everyone"),
            ),
            Kind::Draw => {
                let line = t("One draws, the others guess, each in their own language.");
                (
                    "paint-brush",
                    t("Draw and guess"),
                    line.clone().into_owned(),
                    line,
                )
            }
            Kind::App => return None,
        };
        Some(Own {
            kind: *kind,
            id: kind.path(),
            sign,
            name: name.into_owned(),
            line,
            short: short.into_owned(),
        })
    };
    kinds.iter().filter_map(own).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_answer_of_play_reaches_the_page() {
        let answer = |session: serde_json::Value| {
            serde_json::from_value::<RoomAppOpened>(json!({"session": session, "open": "https://a.example/.zrzur/start?t=1", "launch_token": "L", "person": "7", "referrer_id": "9", "allowed": ["voice.read", "something.new"]})).unwrap()
        };
        let got = handed_over(answer(json!({"_id": "S", "kind": "app", "host": "u", "people": ["u"], "app": {"app_id": "B", "name": "Draw", "known_as": {"u": {"id": "7", "name": "Lina"}}}})), true, Some("x".into())).unwrap();
        assert_eq!(
            (
                got.test,
                got.activity.id.as_str(),
                got.person.as_str(),
                got.allowed.as_slice()
            ),
            (true, "S", "7", &["voice.read".to_owned()][..])
        );
        assert_eq!(got.launch, json!({"custom_id": "x", "referrer_id": "9"}));
        assert!(
            handed_over(
                answer(json!({"_id": "S", "kind": "watch", "host": "u"})),
                false,
                None
            )
            .is_none()
        );
        assert!(
            handed_over(
                answer(json!({"_id": "S", "kind": "app", "host": "u"})),
                false,
                None
            )
            .is_none()
        );
    }
}
