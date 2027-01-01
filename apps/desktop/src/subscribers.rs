//! The modules that follow the events socket, as subscribers of the app
//! state (lane core, step 5). `AppState` applies each server event to the
//! store, then emits `StateEvent::Gateway`; this hands it on. Before, the
//! state called each module itself from its socket loop.

use gpui::{App, Entity};

use crate::state::{AppState, StateEvent};
use zrzur_core::types::EventV1;

/// Subscribes every socket follower to `state` (once, at start).
pub fn subscribe(state: &Entity<AppState>, cx: &mut App) {
    crate::ui::room_apps::link::connect();
    cx.subscribe(state, |state, event: &StateEvent, cx| {
        let StateEvent::Gateway(e) = event else {
            return;
        };
        let e: &EventV1 = e;
        // (lane overlay) what you play: Ready, privacy, refusals
        crate::overlay::activity::on_gateway(e, cx);
        // DM and group calls ringing (voice.rs)
        let me = state.read(cx).store.me.clone();
        crate::voice::on_gateway(e, me.as_deref(), cx);
        // (fixU) moves, the network back, a ringing call's toast and flash
        crate::voice::on_gateway_state(&state, e, cx);
        // team chats show their team (lane rtlfix, ui/avatar.rs `teamOfChat`)
        crate::ui::avatar::on_gateway(e, me.as_deref(), cx);
        // open profiles follow their person (lane pagesx, LiveProfiles)
        crate::ui::pages::live_profiles::on_gateway(e);
        // (lane dmove) the Discord move page follows its move
        crate::ui::discord_move::on_gateway(&state, e, cx);
        // Ask to Join notices (lane pagesx, GameJoinNotices)
        if matches!(
            e,
            EventV1::GameJoinRequest(_) | EventV1::GameJoinAnswer { .. }
        ) {
            crate::ui::pages::game_join_notices::on_gateway(e, &state, cx);
        }
        // soundboard sounds played in your call, and its list (ui/voice/soundboard.rs)
        let files = state.read(cx).config.as_ref().and_then(|c| c.files_url());
        crate::ui::voice::soundboard::on_gateway(e, files, cx);
        // an emoji someone in your call sent (ui/voice/reactions.rs)
        crate::ui::voice::reactions::on_gateway(e, cx);
        // (0067) what runs in the voice rooms
        crate::ui::activity::on_gateway(&state, e, cx);
        // (G-042) a reminder came due: the notice (and a system one when hidden)
        crate::ui::messages::reminders::on_gateway(e, &state, cx);
        // (G-039) the slowmode waits the server gives after a send
        crate::ui::messages::slowmode::on_gateway(e, cx);
        // bots' answers, forms and progress (ui/interactions, lane panels)
        crate::ui::interactions::on_gateway(e, state.clone(), cx);
        // (lane feathers) billing on Ready and when your own badges change
        crate::ui::modals::plus::on_gateway(e, &state, cx);
    })
    .detach();
}
