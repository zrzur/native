//! The other ways to an activity: its entry command in "/", the plus menu of
//! a chat, its bot's profile, and a bot's answer to a button the person
//! pressed. Each ends at the start card; nothing opens before Play there.

use std::cell::Cell;

use gpui::{App, Entity};
use zrzur_i18n::t;

use super::{SIGN, any_allowed, error_text, offered, open_picker, picker, room_allows, start};
use crate::state::AppState;
use crate::ui::kit::snackbar;
use crate::ui::menus::{Entry, Item};

thread_local! {
    /// A card is on its way: a second press does not bring a second one
    static COMING: Cell<bool> = const { Cell::new(false) };
}

fn say(text: impl Into<String>, cx: &mut App) {
    snackbar::notify(text.into(), cx);
}

/// The voice room the person is in, if this may be opened there; says so
/// when there is none
fn my_room(state: &Entity<AppState>, may: fn(&AppState, &str) -> bool, cx: &mut App) -> Option<String> {
    let room = crate::voice::current_channel(cx).filter(|r| may(state.read(cx), r));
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
        let Some(room) = my_room(&state, room_allows, cx) else { return };
        #[cfg(debug_assertions)]
        if let Some(list) = super::dev::list() {
            return show(&state, &room, &app, list, false, cx);
        }
        let Some(api) = state.read(cx).api.clone() else { return };
        COMING.set(true);
        let asked_for = room.clone();
        cx.spawn(async move |cx: &mut gpui::AsyncApp| {
            let got = crate::runtime::run(async move {
                let list = api.room_apps(&asked_for).await?;
                // not known: it asks, which is never wrong
                let known = api.allowed_room_apps().await.unwrap_or_default();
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
                        let known = known.iter().any(|k| k.app_id == app);
                        show(&state, &room, &app, list, known, cx)
                    }
                    Ok(Err(e)) => say(error_text(&e), cx),
                    Err(_) => say(t("Something went wrong."), cx),
                }
            });
        })
        .detach();
    });
}

/// `known`: the person answered its questions before. The card then only says
/// what it is; if it wants something new the server says so on Play.
fn show(state: &Entity<AppState>, room: &str, app: &str, list: zrzur_core::room_app::RoomAppList, known: bool, cx: &mut App) {
    let join = match picker::running(&list) {
        Some((runs, session, _)) if runs == app => Some(session),
        Some(_) => return say(t("Another activity is open in your room."), cx),
        None => None,
    };
    let Some(card) = list.apps.into_iter().find(|a| a.app_id == app) else {
        return say(t("This activity can't be opened in your voice room."), cx);
    };
    let answered: Vec<_> = card.permissions.iter().map(|a| a.id).collect();
    let (state, room) = (state.clone(), room.to_owned());
    if let Some(main) = crate::redraw::main_handle(cx) {
        let _ = main.update(cx, |_, window, cx| start::open_card(&state, &room, card, known.then_some(&answered[..]), &[], join, window, cx));
    }
}

/// "Activities" in the plus menu of a chat, where its server allows them
pub fn plus_item(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<Entry> {
    if !any_allowed(state.read(cx), channel) {
        return None;
    }
    let st = state.clone();
    Some(
        Item::new("composer-activities", t("Activities").into_owned())
            .icon(SIGN)
            .on(move |_, cx| {
                let st = st.clone();
                cx.defer(move |cx| {
                    let Some(room) = my_room(&st, any_allowed, cx) else { return };
                    if let Some(main) = crate::redraw::main_handle(cx) {
                        let _ = main.update(cx, |_, window, cx| open_picker(&st, &room, window, cx));
                    }
                });
            })
            .into(),
    )
}
