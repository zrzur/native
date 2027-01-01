//! (lane parity) The composer's shortcuts, heard by the shell
//! (`Shell::shortcut`) and done here with the conversation's own functions:
//!
//! - Ctrl+E opens the emoji picker (`Composition.tsx`: the emoji button's click)
//! - Ctrl+Shift+U uploads a file (`addFile`)
//! - Ctrl+Shift+8 starts a poll where polls may be made (`createPoll`, `canPoll`)
//! - Ctrl+F goes to the header's search field (`SearchBox.tsx` `onFind`)
//!
//! Each does nothing (and the key goes on) where the web would do nothing:
//! no conversation, no right to write, upload or poll.

use gpui::{Context, Window};
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, can};
use zrzur_logic::keybinds::keymap::ShortcutId;

use super::{ChatView, PickerTarget};

impl ChatView {
    /// Handles one of the composer's shortcuts; `false`: not here.
    pub(crate) fn parity_shortcut(
        &mut self,
        id: ShortcutId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(channel) = self.channel.clone() else {
            return false;
        };
        let s = self.state.read(cx);
        let can_send = can(&s.store, &channel, Permission::SendMessage);
        // a voice channel's page or a forum has no composer of its own here
        let forum = matches!(
            s.store.channels.get(&channel),
            Some(v0::Channel::TextChannel { forum: Some(_), .. })
        );
        match id {
            ShortcutId::OpenEmojiPicker => {
                if !can_send || forum {
                    return false;
                }
                self.toggle_picker(PickerTarget::Composer, window, cx);
                true
            }
            ShortcutId::UploadFile => {
                if !can_send || forum || !self.can_upload(cx) {
                    return false;
                }
                self.pick_files(window, cx);
                true
            }
            ShortcutId::CreatePoll => {
                let can_poll = can_send
                    && !forum
                    && s.config.as_ref().is_some_and(|c| c.feature("polls"))
                    && can(&s.store, &channel, Permission::SendEmbeds)
                    && can(&s.store, &channel, Permission::CreatePolls);
                if !can_poll {
                    return false;
                }
                let state = self.state.clone();
                crate::ui::modals::poll::open_create_poll(window, cx, &state, &channel);
                true
            }
            ShortcutId::SearchChannel => {
                let Some(search) = self.search.clone() else {
                    return false;
                };
                search.update(cx, |b, cx| b.focus(window, cx));
                true
            }
            _ => false,
        }
    }
}
