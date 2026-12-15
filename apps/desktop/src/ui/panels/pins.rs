//! Pinned messages. The web has no pins component of its own: the header's
//! pin button opens `TextSearchSidebar` with `{ pinned: true, sort:
//! "Latest" }` inside `SidePanel` (TextChannel.tsx, `besidePanel() ===
//! "pins"`), and pinning goes through `PinContextMenuButton.tsx` /
//! `modal/modals/PinMessage.tsx`. Here: the panel ([`toggle`]) and the two
//! routes the menu uses ([`pin`], [`unpin`]).

use gpui::{App, Entity, Window};

use super::{Failure, Panel, call};
use crate::state::AppState;

/// Opens the pinned messages beside `channel`, or closes them.
pub fn toggle(state: &Entity<AppState>, channel: &str, window: &mut Window, cx: &mut App) {
    super::toggle(state, channel, Panel::Pins, window, cx);
}

/// Whether the pinned messages of `channel` are open (the header button's
/// pressed look).
pub fn is_open(channel: &str, cx: &App) -> bool {
    super::open_panel(channel, cx) == Some(Panel::Pins)
}

/// `POST /channels/{c}/messages/{m}/pin`; an error goes to the app's error
/// line. The panel refreshes on its next open, as the web's query does.
pub fn pin(state: &Entity<AppState>, channel: &str, message: &str, cx: &mut App) {
    run(state, channel, message, true, cx);
}

/// `DELETE /channels/{c}/messages/{m}/pin`.
pub fn unpin(state: &Entity<AppState>, channel: &str, message: &str, cx: &mut App) {
    run(state, channel, message, false, cx);
}

fn run(state: &Entity<AppState>, channel: &str, message: &str, on: bool, cx: &mut App) {
    let Some(api) = super::api(state, cx) else {
        return;
    };
    let (c, m) = (channel.to_owned(), message.to_owned());
    let st = state.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let result: Result<(), Failure> = call(async move {
            if on {
                api.pin(&c, &m).await
            } else {
                api.unpin(&c, &m).await
            }
        })
        .await;
        if let Err(e) = result {
            let _ = cx.update(|cx| st.update(cx, |s, cx| s.show_error(e.text, cx)));
        }
    })
    .detach();
}
