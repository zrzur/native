//! The other ways to an activity: the launcher, its bot's profile, and a bot's
//! answer to something the person pressed. Each ends at the start card;
//! nothing opens before Play there.

use std::cell::Cell;

use gpui::{App, Entity};
use zrzur_core::room_app::{DataStartRoomApp, RoomAppAllowed, RoomAppCard, RoomAppPermission, RoomAppStarted};
use zrzur_i18n::t;

use super::{error_text, offered, plan, room_allows, start};
use crate::state::AppState;
use crate::ui::kit::snackbar;

thread_local! {
    /// A card is on its way: a second press does not bring a second one
    static COMING: Cell<bool> = const { Cell::new(false) };
}

fn say(text: impl Into<String>, cx: &mut App) {
    snackbar::notify(text.into(), cx);
}

/// The voice room the person is in, if this may be opened there; says so
/// when there is none
fn my_room(state: &Entity<AppState>, cx: &mut App) -> Option<String> {
    let room = crate::voice::current_channel(cx).filter(|r| room_allows(state.read(cx), r));
    #[cfg(debug_assertions)]
    let room = room.or_else(|| super::dev::on().then(String::new));
    if room.is_none() {
        say(t("Join a voice room first, on a server that has activities switched on."), cx);
    }
    room
}

/// Shows the start card of this bot's activity for the voice room the person
/// is in. Only called from something they pressed.
pub fn launch(state: &Entity<AppState>, app: &str, cx: &mut App) {
    let (state, app) = (state.clone(), app.to_owned());
    // callers may be in the middle of drawing or of an event
    cx.defer(move |cx| {
        if !offered(state.read(cx)) || COMING.get() {
            return;
        }
        let Some(room) = my_room(&state, cx) else { return };
        #[cfg(debug_assertions)]
        if let Some(list) = super::dev::list() {
            return show(&state, &room, &app, list, None, cx);
        }
        let Some(api) = state.read(cx).api.clone() else { return };
        COMING.set(true);
        let (asked_for, wanted) = (room.clone(), app.clone());
        cx.spawn(async move |cx: &mut gpui::AsyncApp| {
            let got = crate::runtime::run(async move {
                let list = api.room_apps(&asked_for).await?;
                // not known: it asks, which is never wrong
                let known = api.allowed_room_apps().await.unwrap_or_default();
                if !list.apps.iter().any(|a| a.app_id == wanted) {
                    why_not(&api, &asked_for, &wanted).await?;
                }
                Ok::<_, zrzur_core::ApiError>((list, known))
            })
            .await;
            let _ = cx.update(|cx| {
                COMING.set(false);
                // hung up, or in another room meanwhile
                if crate::voice::current_channel(cx).as_deref() != Some(room.as_str()) {
                    return;
                }
                match got {
                    Ok(Ok((list, known))) => {
                        let known = known.into_iter().find(|k| k.app_id == app);
                        show(&state, &room, &app, list, known, cx)
                    }
                    Ok(Err(e)) => {
                        // gone, stopped or blocked: nothing of it stays here
                        if e.kind().as_deref() == Some("NotFound")
                            && let Some(account) = state.read(cx).open_account_key()
                        {
                            crate::ui::activity::cache::forget_app(&account, &app);
                        }
                        say(error_text(&e), cx)
                    }
                    Err(_) => say(t("Something went wrong."), cx),
                }
            });
        })
        .detach();
    });
}

/// Not in the list: too young for it, no tester, blocked here. Only the
/// server knows; asked without an answer to its card it starts nothing.
async fn why_not(api: &zrzur_core::Api, room: &str, app: &str) -> Result<(), zrzur_core::ApiError> {
    if let RoomAppStarted::Opened(_) = api.start_room_app(room, app, &DataStartRoomApp::default()).await? {
        // allowed since the list was made: the card comes with the next press
        api.leave_room_activity(room).await?;
    }
    Ok(())
}

/// What was answered before, as the card takes it. Another developer asks
/// again from the start. A server that does not say what it asked for: the
/// card only says what the activity is, and the server speaks up on Play.
fn answers(card: &RoomAppCard, known: Option<RoomAppAllowed>) -> (Option<Vec<RoomAppPermission>>, Vec<RoomAppPermission>) {
    match known {
        None => (None, vec![]),
        Some(k) if k.developer != card.developer => (None, k.allowed),
        Some(k) => (Some(k.asked.unwrap_or_else(|| card.permissions.iter().map(|a| a.id).collect())), k.allowed),
    }
}

/// `known`: what the person answered it before
fn show(state: &Entity<AppState>, room: &str, app: &str, list: zrzur_core::room_app::RoomAppList, known: Option<RoomAppAllowed>, cx: &mut App) {
    let join = match plan::runs_in(list.activity.as_ref()) {
        Some((runs, session, _)) if runs == app => Some(session),
        Some(_) => return say(t("Another activity is open in your room."), cx),
        None => None,
    };
    let Some(card) = list.apps.into_iter().find(|a| a.app_id == app) else {
        return say(t("This activity can't be opened in your voice room."), cx);
    };
    let (answered, allowed) = answers(&card, known);
    let (state, room) = (state.clone(), room.to_owned());
    if let Some(main) = crate::redraw::main_handle(cx) {
        let _ = main.update(cx, |_, window, cx| start::open_card(&state, &room, card, answered.as_deref(), &allowed, join, window, cx));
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
            let mut v = json!({"app_id": "B", "developer": "Bird Games", "allowed": ["voice.read"]});
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            Some(serde_json::from_value::<RoomAppAllowed>(v).unwrap())
        };
        let wanted = [VoiceRead, PlaceRead];
        let asks = |k| {
            let (answered, allowed) = answers(&card, k);
            (super::super::rules::asks_new(&wanted, answered.as_deref()), allowed)
        };
        assert_eq!(asks(None), (true, vec![]));
        assert_eq!(asks(known(json!({"asked": ["voice.read"]}))), (true, vec![VoiceRead]), "place.read is new");
        assert_eq!(asks(known(json!({"asked": ["voice.read", "place.read", "later.on"]}))), (false, vec![VoiceRead]), "a no is an answer");
        assert_eq!(asks(known(json!({"developer": "Other", "asked": ["voice.read", "place.read"]}))), (true, vec![VoiceRead]));
        assert_eq!(asks(known(json!({}))), (false, vec![VoiceRead]), "an older server");
    }
}
