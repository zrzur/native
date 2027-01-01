//! What you may do in a server, a channel, or towards another person,
//! computed by the server's own code.
//!
//! The maths is the backend crate `revolt-permissions` itself
//! (`calculate_server_permissions`, `calculate_channel_permissions`,
//! `calculate_user_permissions`). It asks its questions through the
//! `PermissionQuery` trait; the server answers them from the database
//! (`crates/core/database/src/util/permissions.rs`), this module answers them
//! from the [`Store`]. So the app shows a button only when the server will
//! accept the action, and the two cannot drift apart.
//!
//! What a client cannot know (another person's privacy settings, whether a
//! bot is public, every member of every server) is answered the way the web
//! app does: the server decides and says why when it refuses. See
//! [`Query::user_accepts_direct_messages`].

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};
use std::time::SystemTime;

use async_trait::async_trait;
use zrzur_types::models::{Channel, Member, RelationshipStatus as Rel, Server, User};
use zrzur_types::permissions::{
    self as p, ChannelPermission, ChannelType, Override, OverrideField, PermissionQuery,
    RelationshipStatus, UserPermission,
};

use crate::store::Store;

pub use zrzur_types::permissions::{
    ALLOW_IN_TIMEOUT, ChannelPermission as Permission, DEFAULT_PERMISSION_DIRECT_MESSAGE,
    DEFAULT_PERMISSION_SAVED_MESSAGES, DEFAULT_PERMISSION_VIEW_ONLY,
};

/// Whether `perms` holds every bit of `permission`.
pub fn has(perms: u64, permission: ChannelPermission) -> bool {
    let bits = permission as u64;
    perms & bits == bits
}

/// Whether user permissions `perms` hold `permission`.
pub fn has_user(perms: u64, permission: UserPermission) -> bool {
    let bits = permission as u64;
    perms & bits == bits
}

/// Your permissions in a server (server-wide; channel overrides never count).
pub fn server_permissions(store: &Store, server_id: &str) -> u64 {
    Perms::new(store).server(server_id)
}

/// Your permissions in a channel (server channel, thread, DM, group, saved notes).
pub fn channel_permissions(store: &Store, channel_id: &str) -> u64 {
    Perms::new(store).channel(channel_id)
}

/// What you may do towards another person (`UserPermission` bits).
pub fn user_permissions(store: &Store, user_id: &str) -> u64 {
    Perms::new(store).user(user_id)
}

/// Whether you may do `permission` in a channel.
pub fn can(store: &Store, channel_id: &str, permission: ChannelPermission) -> bool {
    has(channel_permissions(store, channel_id), permission)
}

/// "View server as role" (the web's `viewAs.ts`): one server shown as a
/// member who has only these roles sees it. No owner, no staff account, no
/// timeout, no override of their own on a channel. An empty list is
/// @everyone. Only what the app shows changes; the server still uses your
/// own rights.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewAs {
    pub server_id: String,
    pub role_ids: Vec<String>,
}

/// The permission calculator over a [`Store`].
#[derive(Clone)]
pub struct Perms<'a> {
    store: &'a Store,
    view_as: Option<ViewAs>,
    now: SystemTime,
    /// Whose permissions: another member's (`as_user`), else ours
    subject: Option<String>,
}

impl<'a> Perms<'a> {
    pub fn new(store: &'a Store) -> Self {
        Self {
            store,
            view_as: None,
            now: SystemTime::now(),
            subject: None,
        }
    }

    /// Another person's permissions instead of ours (the web's
    /// `member.hasPermission(channel, ...)`, e.g. who may see a channel in
    /// the member list): their roles, ownership, overrides and timeout.
    pub fn as_user(mut self, user_id: impl Into<String>) -> Self {
        self.subject = Some(user_id.into());
        self
    }

    /// Show `server_id` as members with these roles see it.
    pub fn view_as(mut self, server_id: impl Into<String>, role_ids: Vec<String>) -> Self {
        let mut role_ids = role_ids;
        let mut seen = std::collections::HashSet::new();
        role_ids.retain(|r| seen.insert(r.clone()));
        self.view_as = Some(ViewAs {
            server_id: server_id.into(),
            role_ids,
        });
        self
    }

    /// Use a [`ViewAs`] if there is one (no-op for `None`).
    pub fn with_view(mut self, view: Option<ViewAs>) -> Self {
        self.view_as = view;
        self
    }

    /// The time timeouts are measured against (default: now).
    pub fn at(mut self, now: SystemTime) -> Self {
        self.now = now;
        self
    }

    pub fn server(&self, server_id: &str) -> u64 {
        let Some(server) = self.store.servers.get(server_id) else {
            return 0;
        };
        let mut q = self.query();
        q.set_server(server);
        block_on(p::calculate_server_permissions(&mut q)).into()
    }

    pub fn channel(&self, channel_id: &str) -> u64 {
        let Some(channel) = self.store.channels.get(channel_id) else {
            return 0;
        };
        let mut q = self.query();
        q.channel = Some(channel);
        block_on(p::calculate_channel_permissions(&mut q)).into()
    }

    pub fn user(&self, user_id: &str) -> u64 {
        let mut q = self.query();
        q.user = self.store.users.get(user_id);
        q.user_id = Some(user_id.to_owned());
        block_on(p::calculate_user_permissions(&mut q)).into()
    }

    pub fn can(&self, channel_id: &str, permission: ChannelPermission) -> bool {
        has(self.channel(channel_id), permission)
    }

    pub fn can_in_server(&self, server_id: &str, permission: ChannelPermission) -> bool {
        has(self.server(server_id), permission)
    }

    fn query(&self) -> Query<'a> {
        Query {
            store: self.store,
            me: self
                .subject
                .clone()
                .or_else(|| self.store.me.clone())
                .unwrap_or_default(),
            me_user: match &self.subject {
                Some(id) => self.store.users.get(id),
                None => self.store.me(),
            },
            view_as: self.view_as.clone(),
            now: self.now,
            user: None,
            user_id: None,
            channel: None,
            server: None,
            member: None,
            viewing: false,
        }
    }
}

/// What permissions need of one membership.
#[derive(Clone, Debug)]
struct Membership {
    roles: Vec<String>,
    timed_out: bool,
    can_publish: bool,
    can_receive: bool,
}

impl Membership {
    fn of(member: &Member, now: SystemTime) -> Self {
        Self {
            roles: member.roles.clone(),
            timed_out: member.timeout.is_some_and(|t| SystemTime::from(t) > now),
            can_publish: member.can_publish,
            can_receive: member.can_receive,
        }
    }
}

/// The store's answers to the server's questions
/// (as `DatabasePermissionQuery` answers them from the database).
struct Query<'a> {
    store: &'a Store,
    me: String,
    me_user: Option<&'a User>,
    view_as: Option<ViewAs>,
    now: SystemTime,

    /// The other person (user permissions, or a DM's recipient)
    user: Option<&'a User>,
    user_id: Option<String>,
    channel: Option<&'a Channel>,
    server: Option<&'a Server>,
    member: Option<Membership>,
    /// The server in hand is being viewed as roles: no owner, no staff,
    /// no member override
    viewing: bool,
}

impl<'a> Query<'a> {
    fn set_server(&mut self, server: &'a Server) {
        self.server = Some(server);
        match &self.view_as {
            Some(view) if view.server_id == server.id => {
                self.viewing = true;
                self.member = Some(Membership {
                    roles: view.role_ids.clone(),
                    timed_out: false,
                    can_publish: true,
                    can_receive: true,
                });
            }
            _ => {
                self.viewing = false;
                self.member = self
                    .store
                    .member(&server.id, &self.me)
                    .map(|m| Membership::of(m, self.now));
            }
        }
    }

    /// A thread's parent, whose overrides it uses; else the channel itself.
    fn permission_channel(&self) -> Option<&'a Channel> {
        let channel = self.channel?;
        if let Channel::TextChannel {
            parent: Some(parent),
            ..
        } = channel
            && let Some(parent) = self.store.channels.get(parent)
        {
            return Some(parent);
        }
        Some(channel)
    }

    /// The default and role overrides in force: the synced category's, or
    /// the channel's own (database `Channel::effective_overrides`).
    fn effective_overrides(
        &self,
    ) -> Option<(
        Option<OverrideField>,
        &'a std::collections::HashMap<String, OverrideField>,
    )> {
        let channel = self.permission_channel()?;
        let Channel::TextChannel {
            id,
            default_permissions,
            role_permissions,
            permissions_synced,
            ..
        } = channel
        else {
            return None;
        };
        if *permissions_synced
            && let Some(category) = self
                .server
                .and_then(|s| s.categories.as_ref())
                .and_then(|cats| cats.iter().find(|c| c.channels.contains(id)))
        {
            return Some((category.default_permissions, &category.role_permissions));
        }
        Some((*default_permissions, role_permissions))
    }

    /// Lowest role first (a higher rank number is a lower role), as the server orders them.
    fn ordered(&self, overrides: impl Fn(&str) -> Option<OverrideField>) -> Vec<Override> {
        let (Some(server), Some(member)) = (self.server, &self.member) else {
            return vec![];
        };
        let mut roles: Vec<(i64, Override)> = server
            .roles
            .iter()
            .filter(|(id, _)| member.roles.contains(id))
            .filter_map(|(id, role)| overrides(id).map(|o| (role.rank, o.into())))
            .collect();
        // the server sorts by rank, highest number first
        roles.sort_by_key(|r| std::cmp::Reverse(r.0));
        roles.into_iter().map(|(_, o)| o).collect()
    }

    fn other_id(&self) -> Option<&str> {
        self.user.map(|u| u.id.as_str()).or(self.user_id.as_deref())
    }

    /// A server, a group (and unless `without_dm`, a DM) in common
    fn shares_with(&self, other: &str, without_dm: bool) -> bool {
        let store = self.store;
        let server = store.members.keys().any(|(server, user)| {
            user == other
                && store
                    .members
                    .contains_key(&(server.clone(), self.me.clone()))
        });
        server
            || store.channels.values().any(|c| match c {
                Channel::Group { recipients, .. } => {
                    recipients.iter().any(|r| r == other) && recipients.contains(&self.me)
                }
                Channel::DirectMessage { recipients, .. } if !without_dm => {
                    recipients.iter().any(|r| r == other) && recipients.contains(&self.me)
                }
                _ => false,
            })
    }
}

#[async_trait]
impl PermissionQuery for Query<'_> {
    async fn are_we_privileged(&mut self) -> bool {
        !self.viewing && self.me_user.is_some_and(|u| u.privileged)
    }

    async fn are_we_a_bot(&mut self) -> bool {
        self.me_user.is_some_and(|u| u.bot.is_some())
    }

    async fn are_the_users_same(&mut self) -> bool {
        self.other_id().is_some_and(|id| id == self.me)
    }

    async fn user_relationship(&mut self) -> RelationshipStatus {
        let Some(other) = self.other_id() else {
            return RelationshipStatus::None;
        };
        if other == self.me {
            return RelationshipStatus::User;
        }
        let Some(user) = self.user else {
            return RelationshipStatus::None;
        };
        // for permissions the owner counts as the bot itself
        if user.bot.as_ref().is_some_and(|b| b.owner_id == self.me) {
            return RelationshipStatus::User;
        }
        match user.relationship {
            Rel::None => RelationshipStatus::None,
            Rel::User => RelationshipStatus::User,
            Rel::Friend => RelationshipStatus::Friend,
            Rel::Outgoing => RelationshipStatus::Outgoing,
            Rel::Incoming => RelationshipStatus::Incoming,
            Rel::Blocked => RelationshipStatus::Blocked,
            Rel::BlockedOther => RelationshipStatus::BlockedOther,
        }
    }

    async fn user_is_bot(&mut self) -> bool {
        self.user.is_some_and(|u| u.bot.is_some())
    }

    /// Not known to a client (the bot's `public` flag and the server's
    /// bots-in-DMs setting): never assumed.
    async fn user_is_public_bot(&mut self) -> bool {
        false
    }

    async fn have_mutual_connection(&mut self) -> bool {
        let Some(other) = self.other_id().map(str::to_owned) else {
            return false;
        };
        // between a person and a bot, their own DM is no tie
        let one_bot = self.me_user.is_some_and(|u| u.bot.is_some())
            != self.user.is_some_and(|u| u.bot.is_some());
        self.shares_with(&other, one_bot)
    }

    /// Another person's privacy settings are private: as on the web, the
    /// client assumes yes and the server refuses with a reason. Blocking is
    /// known and still closes everything.
    async fn user_accepts_direct_messages(&mut self) -> bool {
        true
    }

    async fn has_user_written_in_channel(&mut self) -> bool {
        let (Some(other), Some(channel)) = (self.other_id(), self.channel) else {
            return false;
        };
        self.store
            .messages
            .get(channel.id())
            .is_some_and(|list| list.by_id.values().any(|m| m.author == other))
    }

    async fn is_user_official(&mut self) -> bool {
        self.user.is_some_and(|u| u.official)
    }

    async fn are_we_server_owner(&mut self) -> bool {
        !self.viewing && self.server.is_some_and(|s| s.owner == self.me)
    }

    async fn are_we_a_member(&mut self) -> bool {
        self.server.is_some() && self.member.is_some()
    }

    async fn get_default_server_permissions(&mut self) -> u64 {
        self.server.map_or(0, |s| s.default_permissions as u64)
    }

    async fn get_our_server_role_overrides(&mut self) -> Vec<Override> {
        let server = self.server;
        self.ordered(|id| server.and_then(|s| s.roles.get(id)).map(|r| r.permissions))
    }

    async fn are_we_timed_out(&mut self) -> bool {
        self.member.as_ref().is_some_and(|m| m.timed_out)
    }

    async fn do_we_have_publish_overwrites(&mut self) -> bool {
        self.member.as_ref().is_none_or(|m| m.can_publish)
    }

    async fn do_we_have_receive_overwrites(&mut self) -> bool {
        self.member.as_ref().is_none_or(|m| m.can_receive)
    }

    async fn get_channel_type(&mut self) -> ChannelType {
        match self.channel {
            Some(Channel::SavedMessages { .. }) => ChannelType::SavedMessages,
            Some(Channel::DirectMessage { .. }) => ChannelType::DirectMessage,
            Some(Channel::Group { .. }) => ChannelType::Group,
            Some(Channel::TextChannel { .. }) => ChannelType::ServerChannel,
            None => ChannelType::Unknown,
        }
    }

    async fn get_default_channel_permissions(&mut self) -> Override {
        match self.channel {
            Some(Channel::Group { permissions, .. }) => Override {
                allow: permissions.unwrap_or(*DEFAULT_PERMISSION_DIRECT_MESSAGE as i64) as u64,
                deny: 0,
            },
            Some(Channel::TextChannel { .. }) => self
                .effective_overrides()
                .and_then(|(d, _)| d)
                .unwrap_or_default()
                .into(),
            _ => Override::default(),
        }
    }

    async fn get_our_channel_role_overrides(&mut self) -> Vec<Override> {
        if !matches!(self.channel, Some(Channel::TextChannel { .. })) {
            return vec![];
        }
        let Some((_, role_permissions)) = self.effective_overrides() else {
            return vec![];
        };
        self.ordered(|id| role_permissions.get(id).copied())
    }

    async fn get_our_channel_member_override(&mut self) -> Option<Override> {
        if self.viewing {
            return None;
        }
        match self.permission_channel() {
            Some(Channel::TextChannel {
                member_permissions, ..
            }) => member_permissions.get(&self.me).map(|o| (*o).into()),
            _ => None,
        }
    }

    /// The channel itself (not a thread's parent), as on the server.
    async fn get_channel_closed_permissions(&mut self) -> u64 {
        match self.channel {
            Some(Channel::TextChannel {
                voice: Some(voice), ..
            }) if voice.temporary.is_some() => {
                let mut closed = 0;
                if voice.locked {
                    closed |= ChannelPermission::Connect as u64;
                }
                if voice.hidden {
                    closed |=
                        ChannelPermission::ViewChannel as u64 | ChannelPermission::Connect as u64;
                }
                closed
            }
            _ => 0,
        }
    }

    async fn do_we_own_the_channel(&mut self) -> bool {
        match self.channel {
            Some(Channel::Group { owner, .. }) => owner == &self.me,
            Some(Channel::SavedMessages { user, .. }) => user == &self.me,
            _ => false,
        }
    }

    async fn are_we_part_of_the_channel(&mut self) -> bool {
        match self.channel {
            Some(Channel::DirectMessage { recipients, .. } | Channel::Group { recipients, .. }) => {
                recipients.contains(&self.me)
            }
            _ => false,
        }
    }

    async fn set_recipient_as_user(&mut self) {
        if let Some(Channel::DirectMessage { recipients, .. }) = self.channel {
            let other = recipients
                .iter()
                .find(|r| **r != self.me)
                .or(recipients.first());
            self.user_id = other.cloned();
            self.user = other.and_then(|id| self.store.users.get(id));
        }
    }

    async fn set_server_from_channel(&mut self) {
        if let Some(Channel::TextChannel { server, .. }) = self.channel {
            if self.server.is_some_and(|s| &s.id == server) {
                return;
            }
            match self.store.servers.get(server) {
                Some(s) => self.set_server(s),
                None => {
                    self.server = None;
                    self.member = None;
                }
            }
        }
    }
}

/// Runs a future that never waits: every answer comes from memory.
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    match future.as_mut().poll(&mut cx) {
        Poll::Ready(v) => v,
        Poll::Pending => unreachable!("a permission query never waits"),
    }
}
