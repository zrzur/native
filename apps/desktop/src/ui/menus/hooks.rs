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
    ReportContent {
        kind: &'static str,
        id: String,
        message: Option<String>,
        label: Option<String>,
    },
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
    /// The status line of a voice room
    VoiceStatus { channel: String },
    /// `create_channel`
    CreateChannel {
        server: String,
        category: Option<String>,
    },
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
    CreateThread {
        channel: String,
        message: String,
        name: String,
    },
    /// `delete_message`
    DeleteMessage { channel: String, message: String },
    /// `remove_link_previews`
    RemoveLinkPreviews { channel: String, message: String },
    /// `pin_message`
    PinMessage { channel: String, message: String },
    /// Who sees a private thread
    ThreadPeople { thread: String },
    /// Follow an announcement channel from another server
    FollowChannel { channel: String },
    /// Send a message to the channels that follow this one
    PublishMessage { channel: String, message: String },
    /// `end_poll`
    EndPoll { channel: String, message: String },
    /// `user_profile`
    UserProfile {
        user: String,
        server: Option<String>,
    },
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
            // the full channel settings (`ChannelSettings.tsx`), as on the web
            state.update(cx, |s, cx| {
                s.open_settings(
                    SettingsTarget::Channel {
                        channel,
                        page: "overview".into(),
                    },
                    cx,
                )
            });
        }
        Dialog::ServerSettings { server } => {
            state.update(cx, |s, cx| {
                s.open_settings(
                    SettingsTarget::Server {
                        server,
                        page: "overview".into(),
                    },
                    cx,
                )
            });
        }
        Dialog::UserSettingsProfile => {
            state.update(cx, |s, cx| {
                s.open_settings(SettingsTarget::User("profile".into()), cx)
            });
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
        Dialog::CreateThread {
            channel,
            message,
            name,
        } => {
            modals::manage::open_create_thread(
                window,
                cx,
                state,
                &channel,
                Some(message),
                Some(name),
            );
        }
        Dialog::VoiceStatus { channel } => {
            modals::manage::open_voice_status(window, cx, state, &channel);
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
        // lane dlgsrv: server identity and folders
        Dialog::ServerIdentity { server, user } => {
            modals::server_manage::open_server_identity(window, cx, state, &server, &user);
        }
        Dialog::EditServerFolder { folder } => {
            modals::server_manage::open_edit_folder(window, cx, state, &folder);
        }
        // lane dlgmsg: moderation and message dialogs
        Dialog::ReportContent {
            kind,
            id,
            message,
            label,
        } => {
            let spec = modals::moderation::ReportTarget::from_store(
                state.read(cx),
                kind,
                &id,
                message,
                label,
            );
            modals::moderation::open_report_content(window, cx, state, spec);
        }
        Dialog::RemindMessage { channel, message } => {
            modals::message::open_remind_message(window, cx, state, &channel, &message, None);
        }
        Dialog::ForwardMessage { channel, message } => {
            modals::message::open_forward_message(window, cx, state, &channel, &message);
        }
        Dialog::DeleteMessage { channel, message } => {
            modals::message::open_delete_message(window, cx, state, &channel, &message);
        }
        Dialog::RemoveLinkPreviews { channel, message } => {
            modals::message::open_remove_link_previews(window, cx, state, &channel, &message);
        }
        Dialog::PinMessage { channel, message } => {
            modals::message::open_pin_message(window, cx, state, &channel, &message);
        }
        Dialog::ThreadPeople { thread } => {
            modals::thread_follow::open_thread_people(window, cx, state, &thread);
        }
        Dialog::FollowChannel { channel } => {
            modals::thread_follow::open_follow_channel(window, cx, state, &channel);
        }
        Dialog::PublishMessage { channel, message } => {
            modals::thread_follow::open_publish_message(window, cx, state, &channel, &message);
        }
        Dialog::TimeoutMember { server, user } => {
            modals::moderation::open_timeout_member(window, cx, state, &server, &user);
        }
        Dialog::RemoveTimeout { server, user } => {
            modals::moderation::open_remove_timeout(window, cx, state, &server, &user);
        }
        Dialog::KickMember { server, user } => {
            modals::moderation::open_kick_member(window, cx, state, &server, &user);
        }
        Dialog::BanMember { server, user } => {
            modals::moderation::open_ban_member(window, cx, state, &server, &user);
        }
        Dialog::BanNonMember { server, user } => {
            modals::moderation::open_ban_non_member(window, cx, state, &server, &user);
        }
        Dialog::RemoveMember { group, user } => {
            modals::moderation::open_remove_member(window, cx, state, &group, &user);
        }
        // (lane routes) `CategorySettings.tsx` opens like a channel's settings
        Dialog::CategorySettings { category, .. } => {
            state.update(cx, |s, cx| {
                s.open_settings(
                    SettingsTarget::Channel {
                        channel: category,
                        page: "overview".into(),
                    },
                    cx,
                )
            });
        }
        // (lane routes) `UserProfileRoles.tsx`
        Dialog::UserProfileRoles { server, user } => {
            modals::profile_roles::open_user_profile_roles(window, cx, state, &server, &user);
        }
        other => missing(other),
    }
}

fn missing(dialog: Dialog) {
    log::warn!("menus: no native dialog for {dialog:?} yet (ui/menus/hooks.rs)");
}
