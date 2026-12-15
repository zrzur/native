//! The dialogs the menus open (the web's `openModal({ type, ... })`).
//!
//! Every menu item that opens a dialog calls [`open`] with a [`Dialog`]. The
//! dialogs that exist natively are called here; the others are hooks for the
//! dialog lanes: when one lands, add its call to the `match` (one line each).
//! Until then the item logs and does nothing.

use gpui::{App, Entity, Window};

use crate::state::{AppState, SettingsTarget};

/// `openModal({ type })`, one variant per modal type the menus use.
#[derive(Clone, Debug)]
pub enum Dialog {
    /// `create_invite`
    CreateInvite { channel: String },
    /// `server_identity`
    ServerIdentity { server: String, user: String },
    /// `settings` / `server`
    ServerSettings { server: String },
    /// `settings` / `channel`
    ChannelSettings { channel: String },
    /// `settings` / `category`
    CategorySettings { server: String, category: String },
    /// `settings` / `user` / `profile`
    UserSettingsProfile,
    /// `report_content` (`kind`: Server, Channel, Message, Attachment, Webhook,
    /// User, CommunityItem)
    ReportContent { kind: &'static str, id: String, message: Option<String>, label: Option<String> },
    /// `supercharge_server`
    SuperchargeServer { server: String },
    /// `promote_server`
    PromoteServer { server: String },
    /// `interests`
    Interests { server: String },
    /// `open_ticket` (a server with kinds of ticket)
    OpenTicket { server: String },
    /// `leave_server`
    LeaveServer { server: String },
    /// `create_channel`
    CreateChannel { server: String, category: Option<String> },
    /// `create_category`
    CreateCategory { server: String },
    /// `delete_channel` (also leaves a group, closes a DM)
    DeleteChannel { channel: String },
    /// `delete_category`
    DeleteCategory { server: String, category: String },
    /// `edit_server_folder`
    EditServerFolder { folder: String },
    /// `remind_message`
    RemindMessage { channel: String, message: String },
    /// `forward_message`
    ForwardMessage { channel: String, message: String },
    /// `create_thread`
    CreateThread { channel: String, message: String, name: String },
    /// `delete_message`
    DeleteMessage { channel: String, message: String },
    /// `remove_link_previews`
    RemoveLinkPreviews { channel: String, message: String },
    /// `pin_message`
    PinMessage { channel: String, message: String },
    /// `end_poll`
    EndPoll { channel: String, message: String },
    /// `user_profile`
    UserProfile { user: String, server: Option<String> },
    /// `user_profile_roles`
    UserProfileRoles { server: String, user: String },
    /// `timeout_member`
    TimeoutMember { server: String, user: String },
    /// `remove_timeout`
    RemoveTimeout { server: String, user: String },
    /// `kick_member`
    KickMember { server: String, user: String },
    /// `ban_member`
    BanMember { server: String, user: String },
    /// `ban_non_member`
    BanNonMember { server: String, user: String },
    /// `remove_member` (from a group)
    RemoveMember { group: String, user: String },
}

/// Opens the dialog, or logs the hook that is still missing.
pub fn open(dialog: Dialog, window: &mut Window, cx: &mut App, state: &Entity<AppState>) {
    use crate::ui::modals;
    match dialog {
        Dialog::CreateInvite { channel } => {
            modals::create_invite(window, cx, state, &channel);
        }
        Dialog::SuperchargeServer { server } => {
            modals::plus_wings::open_supercharge_server(window, cx, state, &server);
        }
        Dialog::LeaveServer { server } => {
            modals::leave_server(window, cx, state, &server);
        }
        Dialog::CreateChannel { server, category } => {
            modals::create_channel(window, cx, state, &server, category);
        }
        Dialog::DeleteChannel { channel } => {
            modals::delete_channel(window, cx, state, &channel);
        }
        Dialog::ChannelSettings { channel } => {
            modals::edit_channel(window, cx, state, &channel);
        }
        Dialog::ServerSettings { server } => {
            state.update(cx, |s, cx| s.open_settings(SettingsTarget::Server { server, page: "overview".into() }, cx));
        }
        Dialog::UserSettingsProfile => {
            state.update(cx, |s, cx| s.open_settings(SettingsTarget::User("profile".into()), cx));
        }
        Dialog::UserProfile { user, server } => {
            crate::ui::profile::open(window, cx, state, &user, server);
        }
        Dialog::OpenTicket { server } => {
            modals::community::open_open_ticket(window, cx, state, &server, None);
        }
        Dialog::CreateCategory { server } => {
            modals::manage::open_create_category(window, cx, state, &server);
        }
        Dialog::DeleteCategory { server, category } => {
            modals::manage::open_delete_category(window, cx, state, &server, &category, None);
        }
        Dialog::CreateThread { channel, message, name } => {
            modals::manage::open_create_thread(window, cx, state, &channel, Some(message), Some(name));
        }
        Dialog::EndPoll { channel, message } => {
            modals::poll::open_end_poll(window, cx, state, &channel, &message);
        }
        Dialog::PromoteServer { server } => {
            modals::promote::open_promote_server(window, cx, state, &server);
        }
        Dialog::Interests { server } => {
            modals::switcher::open_interests(window, cx, state, &server);
        }
        other => missing(other),
    }
}

fn missing(dialog: Dialog) {
    log::warn!("menus: no native dialog for {dialog:?} yet (ui/menus/hooks.rs)");
}
