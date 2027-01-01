//! The other ways to an activity: the launcher, its bot's profile, and a bot's
//! answer to something the person pressed. Each ends at the start card;
//! nothing opens before Play there.

use std::cell::Cell;

use gpui::{App, Entity};
use zrzur_core::room_app::{
    DataStartRoomApp, RoomAppAllowed, RoomAppCard, RoomAppPermission, RoomAppStarted,
};
use zrzur_i18n::t;

use super::{error_text, offered, plan, room_allows, start};
use crate::state::AppState;
use crate::ui::activity;
use crate::ui::kit::snackbar;

thread_local! {
    /// A card is on its way: a second press does not bring a second one
    static COMING: Cell<bool> = const { Cell::new(false) };
}

fn say(text: impl Into<String>, cx: &mut App) {
    snackbar::notify(text.into(), cx);
}

/// Where this may be opened now: the chat on screen, then the voice room the
/// person is in; says so when there is neither
fn my_places(state: &Entity<AppState>, cx: &mut App) -> Vec<String> {
    let s = state.read(cx);
    let chat = s
        .current_channel()
        .filter(|c| activity::chat::may_start(s, c));
    let places: Vec<String> = chat
        .into_iter()
        .chain(crate::voice::current_channel(cx))
        .filter(|r| room_allows(s, r))
        .collect();
    #[cfg(debug_assertions)]
    let places = if places.is_empty() && super::dev::on() {
        vec![String::new()]
    } else {
        places
    };
    if places.is_empty() {
        let chats = s
            .config
            .as_ref()
            .is_some_and(|c| c.feature("room_activity_chats"));
        say(
            if chats {
                t("Open a chat or join a voice room where activities are switched on.")
            } else {
                t("Join a voice room first, on a server that has activities switched on.")
            },
            cx,
        );
    }
    places
}

/// Shows the start card of this bot's activity for the chat on screen, or for
/// the voice room the person is in. Only called from something they pressed.
pub fn launch(state: &Entity<AppState>, app: &str, cx: &mut App) {
    let (state, app) = (state.clone(), app.to_owned());
    // callers may be in the middle of drawing or of an event
    cx.defer(move |cx| {
        if offered(state.read(cx)) && !COMING.get() {
            let places = my_places(&state, cx);
            ask(state, places, app, false, cx);
        }
    });
}

/// The same for this room or chat alone; `test`: the test version beside the
/// published one
pub fn launch_in(state: &Entity<AppState>, room: &str, app: &str, test: bool, cx: &mut App) {
    let (state, room, app) = (state.clone(), room.to_owned(), app.to_owned());
    cx.defer(move |cx| {
        if offered(state.read(cx)) && !COMING.get() {
            ask(state, vec![room], app, test, cx);
        }
    });
}

/// The first of these places that has it gets the card
fn ask(state: Entity<AppState>, places: Vec<String>, app: String, test: bool, cx: &mut App) {
    if places.is_empty() {
        return;
    }
    #[cfg(debug_assertions)]
    if let Some(list) = super::dev::list() {
        return show(&state, &places[0], &app, test, list, None, cx);
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    COMING.set(true);
    let wanted = app.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let got = crate::runtime::run(async move {
            let mut found = None;
            let last = places.len() - 1;
            for (i, room) in places.into_iter().enumerate() {
                let list = match api.room_apps(&room).await {
                    Err(_) if i < last => continue,
                    r => r?,
                };
                let has = list.apps.iter().any(|a| a.app_id == wanted);
                found = Some((room, list));
                if has {
                    break;
                }
            }
            let (room, list) = found.unwrap_or_default();
            // not known: it asks, which is never wrong
            let known = api.allowed_room_apps().await.unwrap_or_default();
            if !list.apps.iter().any(|a| a.app_id == wanted) {
                why_not(&api, &room, &wanted).await?;
            }
            Ok::<_, zrzur_core::ApiError>((room, list, known))
        })
        .await;
        let _ = cx.update(|cx| {
            COMING.set(false);
            match got {
                // hung up, or in another room meanwhile
                Ok(Ok((room, ..))) if !activity::stands_in(&state, &room, cx) => {}
                Ok(Ok((room, list, known))) => {
                    let known = list
                        .apps
                        .iter()
                        .find(|a| a.app_id == app)
                        .and_then(|card| RoomAppAllowed::of(known, card, test));
                    show(&state, &room, &app, test, list, known, cx)
                }
                Ok(Err(e)) => {
                    // gone, stopped or blocked: nothing of it stays here
                    if e.kind().as_deref() == Some("NotFound")
                        && let Some(account) = state.read(cx).open_account_key()
                    {
                        activity::cache::forget_app(&account, &app);
                    }
                    say(error_text(&e), cx)
                }
                Err(_) => say(t("Something went wrong."), cx),
            }
        });
    })
    .detach();
}

/// Not in the list: too young for it, no tester, blocked here. Only the
/// server knows; asked without an answer to its card it starts nothing.
async fn why_not(api: &zrzur_core::Api, room: &str, app: &str) -> Result<(), zrzur_core::ApiError> {
    if let RoomAppStarted::Opened(_) = api
        .start_room_app(room, app, &DataStartRoomApp::default())
        .await?
    {
        // allowed since the list was made: the card comes with the next press
        api.leave_room_activity(room).await?;
    }
    Ok(())
}

/// What was answered before, as the card takes it. Another developer asks
/// again from the start. A server that does not say what it asked for: the
/// card only says what the activity is, and the server speaks up on Play.
fn answers(
    card: &RoomAppCard,
    known: Option<RoomAppAllowed>,
) -> (Option<Vec<RoomAppPermission>>, Vec<RoomAppPermission>) {
    match known {
        None => (None, vec![]),
        Some(k) if k.developer != card.developer => (None, k.allowed),
        Some(k) => (
            Some(
                k.asked
                    .unwrap_or_else(|| card.permissions.iter().map(|a| a.id).collect()),
            ),
            k.allowed,
        ),
    }
}

/// `known`: what the person answered it before
fn show(
    state: &Entity<AppState>,
    room: &str,
    app: &str,
    test: bool,
    list: zrzur_core::room_app::RoomAppList,
    known: Option<RoomAppAllowed>,
    cx: &mut App,
) {
    let chat = activity::chat::may_be_here(state.read(cx), room);
    // the test version stands apart from what runs in the room
    let join = match if test {
        None
    } else {
        plan::runs_in(list.activity.as_ref())
    } {
        Some((runs, session, _)) if runs == app => Some(session),
        Some(other) if plan::in_the_way(&other, app) => {
            return say(
                if chat {
                    t("Another activity is open here.")
                } else {
                    t("Another activity is open in your room.")
                },
                cx,
            );
        }
        None if test => list
            .tests
            .iter()
            .find(|a| a.app.as_ref().is_some_and(|x| x.app_id == app))
            .map(|a| a.id.clone()),
        _ => None,
    };
    let Some(mut card) = list.apps.into_iter().find(|a| a.app_id == app) else {
        return say(
            if chat {
                t("This activity can't be opened here.")
            } else {
                t("This activity can't be opened in your voice room.")
            },
            cx,
        );
    };
    // stopped or changed since the press: the published one is another thing
    if test && !card.can_test {
        return say(t("The test version can't be opened now."), cx);
    }
    card.test |= test;
    let (answered, allowed) = answers(&card, known);
    let (state, room) = (state.clone(), room.to_owned());
    if let Some(main) = crate::redraw::main_handle(cx) {
        let _ = main.update(cx, |_, window, cx| {
            start::open_card(
                &state,
                &room,
                card,
                answered.as_deref(),
                &allowed,
                join,
                window,
                cx,
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RoomAppPermission::{PlaceRead, VoiceRead};
    use serde_json::json;

    /// One card: what is new is asked on the first one
    #[test]
    fn the_first_card_knows_what_was_asked_before() {
        let card: RoomAppCard = serde_json::from_value(json!({"app_id": "B", "name": "Sketch", "developer": "Bird Games",
            "permissions": [{"id": "voice.read", "reason": "a"}, {"id": "place.read", "reason": "b"}]}))
        .unwrap();
        let known = |more: serde_json::Value| {
            let mut v =
                json!({"app_id": "B", "developer": "Bird Games", "allowed": ["voice.read"]});
            v.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            Some(serde_json::from_value::<RoomAppAllowed>(v).unwrap())
        };
        let wanted = [VoiceRead, PlaceRead];
        let asks = |k| {
            let (answered, allowed) = answers(&card, k);
            (
                super::super::rules::asks_new(&wanted, answered.as_deref()),
                allowed,
            )
        };
        assert_eq!(asks(None), (true, vec![]));
        assert_eq!(
            asks(known(json!({"asked": ["voice.read"]}))),
            (true, vec![VoiceRead]),
            "place.read is new"
        );
        assert_eq!(
            asks(known(
                json!({"asked": ["voice.read", "place.read", "later.on"]})
            )),
            (false, vec![VoiceRead]),
            "a no is an answer"
        );
        assert_eq!(
            asks(known(
                json!({"developer": "Other", "asked": ["voice.read", "place.read"]})
            )),
            (true, vec![VoiceRead])
        );
        assert_eq!(
            asks(known(json!({}))),
            (false, vec![VoiceRead]),
            "an older server"
        );
    }
}
