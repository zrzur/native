//! The client state: everything the screens show, built only from what the
//! server sends (Ready, fetched pages, live events). Pure data, no I/O, so
//! every event is unit-tested. Mirrors the web SDK's `solid/events/v1.ts`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

use zrzur_types::EventV1;
use zrzur_types::models::{
    Channel, ChannelUnread, Emoji, Member, Message, RelationshipStatus, Server, User, UserSettings,
    UserVoiceState,
};

use crate::patch::{self, fields};

/// Messages of one channel that we hold, in id (time) order.
#[derive(Clone, Debug, Default)]
pub struct ChannelMessages {
    /// id → message; ULIDs sort by time.
    pub by_id: BTreeMap<String, Message>,
    /// The server has nothing older than the first one we hold.
    pub reached_start: bool,
    /// We hold the newest messages (live events can be appended).
    pub at_end: bool,
}

impl ChannelMessages {
    pub fn insert(&mut self, mut m: Message) {
        // (security M1) an encrypted message's words come only from this
        // device's decryption, never from what the server puts beside it
        if m.e2ee.is_some() {
            m.content = None;
            crate::known_encrypted::mark(&m.channel);
        }
        self.by_id.insert(m.id.clone(), m);
    }

    pub fn oldest(&self) -> Option<&str> {
        self.by_id.keys().next().map(String::as_str)
    }

    pub fn newest(&self) -> Option<&str> {
        self.by_id.keys().next_back().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// Keeps at most `keep` newest messages (the web's message pruner).
    pub fn prune(&mut self, keep: usize) {
        while self.by_id.len() > keep {
            if let Some(first) = self.by_id.keys().next().cloned() {
                self.by_id.remove(&first);
                self.reached_start = false;
            }
        }
    }
}

/// What an event changed, so the UI can refresh only what it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub servers: bool,
    pub channels: HashSet<String>,
    pub channel_list: bool,
    pub messages: HashSet<String>,
    pub users: bool,
    pub members: bool,
    pub typing: HashSet<String>,
    pub unreads: bool,
    pub voice: bool,
    pub settings: bool,
    pub emojis: bool,
    pub relationships: bool,
    /// The server signed us out.
    pub logged_out: bool,
    /// Ready arrived: everything changed.
    pub all: bool,
}

impl Changes {
    pub fn any(&self) -> bool {
        *self != Changes::default()
    }

    pub fn merge(&mut self, o: Changes) {
        self.servers |= o.servers;
        self.channels.extend(o.channels);
        self.channel_list |= o.channel_list;
        self.messages.extend(o.messages);
        self.users |= o.users;
        self.members |= o.members;
        self.typing.extend(o.typing);
        self.unreads |= o.unreads;
        self.voice |= o.voice;
        self.settings |= o.settings;
        self.emojis |= o.emojis;
        self.relationships |= o.relationships;
        self.logged_out |= o.logged_out;
        self.all |= o.all;
    }
}

/// How long a typing notice lasts without a stop (web: 3 s refreshes).
pub const TYPING_TIMEOUT: Duration = Duration::from_secs(6);

/// How far a server's member list is loaded on this connection (the web's
/// `Server.#synced` / `#syncing`). Ready empties it, as the web's
/// `resetSyncStatus` on a reconnect: the list is loaded again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberSync {
    /// A load is running (`full`: offline members too)
    Loading { full: bool },
    /// The online members are here (a large server)
    Online,
    /// Every member is here
    Full,
}

#[derive(Default)]
pub struct Store {
    pub me: Option<String>,
    pub users: HashMap<String, User>,
    pub servers: HashMap<String, Server>,
    pub channels: HashMap<String, Channel>,
    /// (server, user) → member
    pub members: HashMap<(String, String), Member>,
    pub emojis: HashMap<String, Emoji>,
    pub messages: HashMap<String, ChannelMessages>,
    /// channel → unread state
    pub unreads: HashMap<String, ChannelUnread>,
    /// channel → user → since
    pub typing: HashMap<String, HashMap<String, Instant>>,
    /// voice channel → people in it
    pub voice: HashMap<String, Vec<UserVoiceState>>,
    /// voice channel → what its people say they are doing; gone with the last
    pub voice_status: HashMap<String, String>,
    /// synced settings, key → (timestamp, JSON string)
    pub settings: UserSettings,
    /// Event types we received but do not keep yet (parity tracking).
    pub unhandled: BTreeMap<&'static str, u64>,
    pub ready: bool,
    /// (lane gaps) Ready's `policy_changes` still to show (the web's
    /// `policyChanges` event): each as the server's JSON (`description`,
    /// `url`, `effective_time`, `translations`); the app takes them once.
    pub policy_changes: Vec<serde_json::Value>,
    /// server → how far its member list is loaded ([`MemberSync`])
    pub member_sync: HashMap<String, MemberSync>,
}

impl Store {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the member list of `server` still has to be loaded
    /// (`syncMembers(excludeOffline)`): once per connection; a full load
    /// after an online-only one; never twice at the same time.
    pub fn needs_member_sync(&self, server: &str, exclude_offline: bool) -> bool {
        match self.member_sync.get(server) {
            None => true,
            Some(MemberSync::Full) | Some(MemberSync::Loading { full: true }) => false,
            Some(MemberSync::Online) => !exclude_offline,
            // an online-only load runs: a full one waits for it
            Some(MemberSync::Loading { full: false }) => false,
        }
    }

    /// Starts a member load if one is needed; `true`: the caller loads it.
    pub fn begin_member_sync(&mut self, server: &str, exclude_offline: bool) -> bool {
        if !self.needs_member_sync(server, exclude_offline) {
            return false;
        }
        self.member_sync.insert(
            server.to_owned(),
            MemberSync::Loading {
                full: !exclude_offline,
            },
        );
        true
    }

    /// A member load ended (`ok`: every page came); a failed one may be tried again.
    pub fn end_member_sync(&mut self, server: &str, full: bool, ok: bool) {
        // Ready in between emptied the map: that load's answer is not the
        // new connection's, so it marks nothing
        if self.member_sync.get(server) != Some(&MemberSync::Loading { full }) {
            return;
        }
        if ok {
            self.member_sync.insert(
                server.to_owned(),
                if full {
                    MemberSync::Full
                } else {
                    MemberSync::Online
                },
            );
        } else {
            self.member_sync.remove(server);
        }
    }

    // ------------------------------------------------------------ queries

    pub fn me(&self) -> Option<&User> {
        self.me.as_ref().and_then(|id| self.users.get(id))
    }

    pub fn user(&self, id: &str) -> Option<&User> {
        self.users.get(id)
    }

    pub fn member(&self, server: &str, user: &str) -> Option<&Member> {
        self.members.get(&(server.to_owned(), user.to_owned()))
    }

    /// Name as shown in a place: server nickname, else display name, else username.
    pub fn display_name(&self, user: &str, server: Option<&str>) -> String {
        if let Some(nick) = server
            .and_then(|s| self.member(s, user))
            .and_then(|m| m.nickname.clone())
        {
            return nick;
        }
        match self.users.get(user) {
            Some(u) => u.display_name.clone().unwrap_or_else(|| u.username.clone()),
            None => String::new(),
        }
    }

    /// Servers in the person's order (synced `ordering` setting), then the rest.
    pub fn ordered_servers(&self) -> Vec<&Server> {
        let order: Vec<String> = self
            .settings
            .get("ordering")
            .and_then(|(_, json)| serde_json::from_str::<serde_json::Value>(json).ok())
            .and_then(|v| v.get("servers").cloned())
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        let mut out: Vec<&Server> = order.iter().filter_map(|id| self.servers.get(id)).collect();
        let mut rest: Vec<&Server> = self
            .servers
            .values()
            .filter(|s| !order.contains(&s.id))
            .collect();
        rest.sort_by(|a, b| a.id.cmp(&b.id));
        out.extend(rest);
        out
    }

    /// DMs and groups, newest activity first (the home sidebar).
    pub fn conversations(&self) -> Vec<&Channel> {
        let mut list: Vec<&Channel> = self
            .channels
            .values()
            .filter(|c| match c {
                Channel::DirectMessage { active, .. } => *active,
                Channel::Group { .. } => true,
                _ => false,
            })
            .collect();
        list.sort_by(|a, b| last_activity(b).cmp(&last_activity(a)));
        list
    }

    /// The other person in a DM.
    pub fn dm_partner(&self, channel: &Channel) -> Option<&User> {
        match channel {
            Channel::DirectMessage { recipients, .. } => recipients
                .iter()
                .find(|r| Some(*r) != self.me.as_ref())
                .and_then(|id| self.users.get(id)),
            _ => None,
        }
    }

    pub fn friends(&self) -> Vec<&User> {
        self.users
            .values()
            .filter(|u| u.relationship == RelationshipStatus::Friend)
            .collect()
    }

    pub fn incoming_requests(&self) -> Vec<&User> {
        self.users
            .values()
            .filter(|u| u.relationship == RelationshipStatus::Incoming)
            .collect()
    }

    /// A server's sidebar as the web's `ServerSidebar` builds it with
    /// `orderedCategories` (`zrzur_logic::nav::ordering::ordered_categories`;
    /// the same steps are kept here because zrzur-core does not depend on
    /// zrzur-logic): the "default" group (stored or not) first, with no
    /// title, holding its stored channels plus every channel no category
    /// claims in the server's order; then every other stored category in its
    /// order. A stored "default" with no known channel is dropped. Channels
    /// that do not exist (yet) are left out.
    pub fn server_layout(&self, server: &Server) -> Vec<(Option<(String, String)>, Vec<String>)> {
        const DEFAULT_ID: &str = "default";
        let exists = |c: &String| self.channels.contains_key(c);
        let known: Vec<&String> = server.channels.iter().filter(|c| exists(c)).collect();
        let known_set: HashSet<&String> = known.iter().copied().collect();
        let categories = server.categories.clone().unwrap_or_default();
        let claimed: HashSet<&String> = categories.iter().flat_map(|c| c.channels.iter()).collect();
        let mut seen = HashSet::new();
        let uncategorised: Vec<String> = known
            .iter()
            .filter(|c| !claimed.contains(**c) && seen.insert(**c))
            .map(|c| (*c).clone())
            .collect();
        let mut default: Vec<String> = Vec::new();
        let mut rest = Vec::new();
        for cat in &categories {
            let list: Vec<String> = cat.channels.iter().filter(|c| exists(c)).cloned().collect();
            if cat.id == DEFAULT_ID {
                if cat.channels.iter().any(|c| known_set.contains(c)) {
                    default.extend(list);
                }
                continue;
            }
            rest.push((Some((cat.id.clone(), cat.title.clone())), list));
        }
        default.extend(uncategorised);
        let mut out = Vec::new();
        if !default.is_empty() {
            out.push((None, default));
        }
        out.extend(rest);
        out
    }

    /// The posts of a forum that are here: id, last activity, archived.
    /// Empty for every other channel.
    fn posts<'a>(&'a self, forum: &'a str) -> impl Iterator<Item = (&'a str, &'a str, bool)> {
        let is_forum = matches!(
            self.channels.get(forum),
            Some(Channel::TextChannel { forum: Some(_), .. })
        );
        self.channels
            .values()
            .filter(move |_| is_forum)
            .filter_map(move |c| match c {
                Channel::TextChannel {
                    id,
                    parent: Some(p),
                    thread: Some(t),
                    last_message_id,
                    ..
                } if p == forum => Some((
                    id.as_str(),
                    last_message_id.as_deref().unwrap_or(id),
                    t.archived,
                )),
                _ => None,
            })
    }

    /// Whether a post has something new (`postUnread` of unreadRules.ts).
    /// `seen`: what the reader has seen of the forum's list; it counts for
    /// posts never opened.
    pub fn post_unread(&self, post: &str, last: &str, archived: bool, seen: Option<&str>) -> bool {
        if self.mention_count(post) > 0 {
            return true;
        }
        // the newest message is one's own, or nobody wrote in one's own post
        let own = self
            .messages
            .get(post)
            .and_then(|m| m.by_id.get(last))
            .map(|m| m.author.as_str())
            .or_else(|| match self.channels.get(post) {
                Some(Channel::TextChannel {
                    thread: Some(t), ..
                }) if last == post => Some(t.owner.as_str()),
                _ => None,
            });
        if archived || (own.is_some() && own == self.me.as_deref()) {
            return false;
        }
        let mark = self
            .unreads
            .get(post)
            .and_then(|u| u.last_id.as_deref())
            .or(seen);
        mark.is_none_or(|mark| mark < last)
    }

    /// The posts of a forum with something new for the reader
    pub fn unread_posts(&self, forum: &str) -> Vec<String> {
        let seen = self.unreads.get(forum).and_then(|u| u.last_id.as_deref());
        self.posts(forum)
            .filter(|(id, last, old)| self.post_unread(id, last, *old, seen))
            .map(|(id, ..)| id.to_owned())
            .collect()
    }

    /// What a channel is read up to when all of it is read: its newest
    /// message, for a forum the newest activity of its posts.
    pub fn newest(&self, channel: &str) -> Option<String> {
        let own = self.channels.get(channel).and_then(last_message_id);
        own.or_else(|| self.posts(channel).map(|(_, last, _)| last).max())
            .map(str::to_owned)
    }

    pub fn is_unread(&self, channel: &str) -> bool {
        let Some(c) = self.channels.get(channel) else {
            return false;
        };
        // a forum has no messages of its own: its posts carry them
        if matches!(c, Channel::TextChannel { forum: Some(_), .. }) {
            let seen = self.unreads.get(channel).and_then(|u| u.last_id.as_deref());
            return self
                .posts(channel)
                .any(|(id, last, old)| self.post_unread(id, last, old, seen));
        }
        let Some(last) = last_message_id(c) else {
            return false;
        };
        match self.unreads.get(channel).and_then(|u| u.last_id.as_deref()) {
            Some(seen) => seen < last,
            None => true,
        }
    }

    pub fn mention_count(&self, channel: &str) -> usize {
        self.unreads
            .get(channel)
            .map(|u| u.mentions.len())
            .unwrap_or(0)
    }

    /// The mentions the channel list shows beside a channel: a forum adds
    /// up those of its posts.
    pub fn mentions_in(&self, channel: &str) -> usize {
        self.mention_count(channel)
            + self
                .posts(channel)
                .map(|(id, ..)| self.mention_count(id))
                .sum::<usize>()
    }

    /// (unread, mentions) for a server.
    pub fn server_unread(&self, server: &str) -> (bool, usize) {
        let Some(s) = self.servers.get(server) else {
            return (false, 0);
        };
        let mut unread = false;
        let mut mentions = 0;
        for c in &s.channels {
            unread |= self.is_unread(c);
            mentions += self.mentions_in(c);
        }
        (unread, mentions)
    }

    pub fn typing_in(&self, channel: &str) -> Vec<&str> {
        let now = Instant::now();
        let mut list: Vec<&str> = self
            .typing
            .get(channel)
            .map(|m| {
                m.iter()
                    .filter(|(u, since)| {
                        now.duration_since(**since) < TYPING_TIMEOUT && Some(*u) != self.me.as_ref()
                    })
                    .map(|(u, _)| u.as_str())
                    .collect()
            })
            .unwrap_or_default();
        list.sort();
        list
    }

    /// Drops stale typing notices; returns the channels that changed.
    pub fn expire_typing(&mut self) -> HashSet<String> {
        let now = Instant::now();
        let mut changed = HashSet::new();
        for (channel, users) in self.typing.iter_mut() {
            let before = users.len();
            users.retain(|_, since| now.duration_since(*since) < TYPING_TIMEOUT);
            if users.len() != before {
                changed.insert(channel.clone());
            }
        }
        changed
    }

    // ------------------------------------------------------------- writes

    /// Whether an older page (asked for before `before`) still joins the
    /// history held. When the channel was pruned or dropped meanwhile it does
    /// not: adding it would leave a hole that never fills.
    pub fn joins(&self, channel: &str, before: Option<&str>) -> bool {
        before.is_none() || self.messages.get(channel).and_then(|l| l.oldest()) == before
    }

    /// A page of messages from `GET /channels/:id/messages`.
    pub fn apply_page(
        &mut self,
        channel: &str,
        messages: Vec<Message>,
        users: Vec<User>,
        members: Vec<Member>,
        requested: usize,
        newest: bool,
    ) {
        for u in users {
            self.users.insert(u.id.clone(), u);
        }
        for m in members {
            self.members
                .insert((m.id.server.clone(), m.id.user.clone()), m);
        }
        let list = self.messages.entry(channel.to_owned()).or_default();
        if messages.len() < requested {
            list.reached_start = true;
        }
        if newest {
            list.at_end = true;
        }
        for m in messages {
            list.insert(m);
        }
    }

    /// A page of a server's member list (`GET /servers/:id/members`).
    /// A page of a server's members, added as the web's `syncMembers` does
    /// (`hydrateIfNotHas`): who is known already stays as the events keep
    /// them (our own user is never swapped for the list's copy).
    /// A member whose user the page lacks (a deleted account) is skipped,
    /// as the web does, so no "Unknown user" row shows.
    pub fn apply_members(&mut self, page: crate::models::AllMemberResponse) {
        let listed: HashSet<String> = page.users.iter().map(|u| u.id.clone()).collect();
        for user in page.users {
            self.users.entry(user.id.clone()).or_insert(user);
        }
        for member in page.members {
            if !listed.contains(&member.id.user) {
                continue;
            }
            self.members
                .entry((member.id.server.clone(), member.id.user.clone()))
                .or_insert(member);
        }
    }

    pub fn upsert_user(&mut self, user: User) {
        self.users.insert(user.id.clone(), user);
    }

    /// Applies one server event. Returns what changed.
    pub fn apply(&mut self, event: EventV1) -> Changes {
        let mut ch = Changes::default();
        match event {
            EventV1::Ready {
                users,
                servers,
                channels,
                members,
                emojis,
                voice_states,
                user_settings,
                channel_unreads,
                policy_changes,
                session_id: _,
            } => {
                let keep_messages = std::mem::take(&mut self.messages);
                *self = Store {
                    me: self.me.take(),
                    unhandled: std::mem::take(&mut self.unhandled),
                    ..Default::default()
                };
                // (lane gaps) kept for the app's "Review policy changes"
                self.policy_changes = policy_changes
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|c| serde_json::to_value(c).ok())
                    .collect();
                // Messages fetched before a reconnect stay, but are no longer
                // known to be the newest: the screen fetches again.
                self.messages = keep_messages;
                for list in self.messages.values_mut() {
                    list.at_end = false;
                }
                for u in users.unwrap_or_default() {
                    if u.relationship == RelationshipStatus::User {
                        self.me = Some(u.id.clone());
                    }
                    self.users.insert(u.id.clone(), u);
                }
                for s in servers.unwrap_or_default() {
                    self.servers.insert(s.id.clone(), s);
                }
                for c in channels.unwrap_or_default() {
                    self.channels.insert(c.id().to_owned(), c);
                }
                for m in members.unwrap_or_default() {
                    self.members
                        .insert((m.id.server.clone(), m.id.user.clone()), m);
                }
                for e in emojis.unwrap_or_default() {
                    self.emojis.insert(e.id.clone(), e);
                }
                for v in voice_states.unwrap_or_default() {
                    self.set_voice_status(&v.id, v.status);
                    self.voice.insert(v.id.clone(), v.participants);
                }
                if let Some(s) = user_settings {
                    self.settings = s;
                }
                for u in channel_unreads.unwrap_or_default() {
                    self.unreads.insert(u.id.channel.clone(), u);
                }
                self.ready = true;
                ch.all = true;
            }

            // -------------------------------------------------- messages
            EventV1::Message(m) => {
                let channel = m.channel.clone();
                if let Some(author) = m.user.clone() {
                    self.users.entry(author.id.clone()).or_insert(author);
                }
                if let Some(member) = m.member.clone() {
                    self.members
                        .insert((member.id.server.clone(), member.id.user.clone()), member);
                }
                if let Some(t) = self.typing.get_mut(&channel)
                    && t.remove(&m.author).is_some()
                {
                    ch.typing.insert(channel.clone());
                }
                // the channel's last message moves on
                if let Some(c) = self.channels.get_mut(&channel) {
                    set_last_message_id(c, &m.id);
                    ch.channel_list = true;
                }
                if self.me.as_deref() == Some(m.author.as_str()) {
                    self.mark_read(&channel, &m.id);
                    ch.unreads = true;
                } else if self.mentions_me(&m) {
                    let u = self
                        .unreads
                        .entry(channel.clone())
                        .or_insert_with(|| empty_unread(&channel, self.me.as_deref()));
                    u.mentions.push(m.id.clone());
                    ch.unreads = true;
                } else {
                    ch.unreads = true;
                }
                let list = self.messages.entry(channel.clone()).or_default();
                // (lane functest) a message into a channel never loaded is
                // kept, but does not make the list "the newest page": opening
                // the channel must still fetch the history before it (was: only
                // this one message drawn, a big gap above it)
                if list.at_end || list.is_empty() {
                    list.insert(m);
                    ch.messages.insert(channel);
                }
            }
            EventV1::MessageUpdate {
                id,
                channel,
                data,
                clear,
            } => {
                if let Some(m) = self.find_message(&channel, &id) {
                    // (security M1) keep the decrypted words of an encrypted
                    // message: plain `content` from the server is not taken
                    let kept = m.e2ee.is_some().then(|| m.content.clone());
                    patch::apply(m, &data, &fields::all(&clear, fields::message));
                    if m.e2ee.is_some() {
                        m.content = kept.flatten();
                    }
                    ch.messages.insert(channel);
                }
            }
            EventV1::MessageAppend {
                id,
                channel,
                append,
            } => {
                if let Some(m) = self.find_message(&channel, &id) {
                    if let Some(embeds) = append.embeds {
                        m.embeds.get_or_insert_with(Vec::new).extend(embeds);
                    }
                    ch.messages.insert(channel);
                }
            }
            EventV1::MessageDelete { id, channel } => {
                if let Some(list) = self.messages.get_mut(&channel) {
                    list.by_id.remove(&id);
                }
                if let Some(u) = self.unreads.get_mut(&channel) {
                    u.mentions.retain(|x| x != &id);
                }
                ch.messages.insert(channel);
                ch.unreads = true;
            }
            EventV1::BulkMessageDelete { channel, ids } => {
                if let Some(list) = self.messages.get_mut(&channel) {
                    for id in &ids {
                        list.by_id.remove(id);
                    }
                }
                // a mention goes with its message, as in a single delete
                if let Some(u) = self.unreads.get_mut(&channel) {
                    u.mentions.retain(|x| !ids.contains(x));
                }
                ch.messages.insert(channel);
                ch.unreads = true;
            }
            EventV1::MessageReact {
                id,
                channel_id,
                user_id,
                emoji_id,
            } => {
                if let Some(m) = self.find_message(&channel_id, &id) {
                    m.reactions.entry(emoji_id).or_default().insert(user_id);
                    ch.messages.insert(channel_id);
                }
            }
            EventV1::MessageUnreact {
                id,
                channel_id,
                user_id,
                emoji_id,
            } => {
                if let Some(m) = self.find_message(&channel_id, &id) {
                    if let Some(set) = m.reactions.get_mut(&emoji_id) {
                        set.shift_remove(&user_id);
                        if set.is_empty() {
                            m.reactions.shift_remove(&emoji_id);
                        }
                    }
                    ch.messages.insert(channel_id);
                }
            }
            EventV1::MessageRemoveReaction {
                id,
                channel_id,
                emoji_id,
            } => {
                if let Some(m) = self.find_message(&channel_id, &id) {
                    m.reactions.shift_remove(&emoji_id);
                    ch.messages.insert(channel_id);
                }
            }
            EventV1::MessagePollVoteAdd {
                id,
                channel_id,
                answers,
                version,
                ..
            }
            | EventV1::MessagePollVoteRemove {
                id,
                channel_id,
                answers,
                version,
                ..
            } => {
                if let Some(poll) = self
                    .find_message(&channel_id, &id)
                    .and_then(|m| m.poll.as_mut())
                    && version >= poll.version
                {
                    for count in answers {
                        if let Some(a) = poll.answers.iter_mut().find(|a| a.id == count.id) {
                            a.count = count.count;
                        }
                    }
                    poll.version = version;
                    ch.messages.insert(channel_id);
                }
            }
            EventV1::MessagePollChoice {
                id,
                channel_id,
                answers,
                version,
            } => {
                if let Some(poll) = self
                    .find_message(&channel_id, &id)
                    .and_then(|m| m.poll.as_mut())
                {
                    poll.me = Some(answers);
                    poll.version = poll.version.max(version);
                    ch.messages.insert(channel_id);
                }
            }
            EventV1::MessagePollEnd {
                id,
                channel_id,
                answers,
                version,
                ..
            } => {
                if let Some(poll) = self
                    .find_message(&channel_id, &id)
                    .and_then(|m| m.poll.as_mut())
                {
                    for count in answers {
                        if let Some(a) = poll.answers.iter_mut().find(|a| a.id == count.id) {
                            a.count = count.count;
                        }
                    }
                    poll.ended = true;
                    poll.version = poll.version.max(version);
                    ch.messages.insert(channel_id);
                }
            }

            // -------------------------------------------------- channels
            EventV1::ChannelCreate(c) => {
                let id = c.id().to_owned();
                if let Channel::TextChannel { server, .. } = &c
                    && let Some(s) = self.servers.get_mut(server)
                    && !s.channels.contains(&id)
                {
                    s.channels.push(id.clone());
                    ch.servers = true;
                }
                self.channels.insert(id.clone(), c);
                ch.channels.insert(id);
                ch.channel_list = true;
            }
            EventV1::ChannelUpdate { id, data, clear } => {
                if let Some(c) = self.channels.get_mut(&id) {
                    patch::apply(c, &data, &fields::all(&clear, fields::channel));
                    ch.channels.insert(id);
                    ch.channel_list = true;
                }
            }
            EventV1::ChannelDelete { id } => {
                if let Some(Channel::TextChannel { server, .. }) = self.channels.remove(&id)
                    && let Some(s) = self.servers.get_mut(&server)
                {
                    s.channels.retain(|c| c != &id);
                    ch.servers = true;
                }
                self.messages.remove(&id);
                self.unreads.remove(&id);
                ch.channels.insert(id);
                ch.channel_list = true;
            }
            EventV1::ChannelGroupJoin { id, user } => {
                if let Some(Channel::Group { recipients, .. }) = self.channels.get_mut(&id)
                    && !recipients.contains(&user)
                {
                    recipients.push(user);
                }
                ch.channels.insert(id);
            }
            EventV1::ChannelGroupLeave { id, user } => {
                if self.me.as_deref() == Some(user.as_str()) {
                    self.channels.remove(&id);
                    ch.channel_list = true;
                } else if let Some(Channel::Group { recipients, .. }) = self.channels.get_mut(&id) {
                    recipients.retain(|r| r != &user);
                }
                ch.channels.insert(id);
            }
            EventV1::ChannelStartTyping { id, user } => {
                self.typing
                    .entry(id.clone())
                    .or_default()
                    .insert(user, Instant::now());
                ch.typing.insert(id);
            }
            EventV1::ChannelStopTyping { id, user } => {
                if let Some(t) = self.typing.get_mut(&id) {
                    t.remove(&user);
                }
                ch.typing.insert(id);
            }
            EventV1::ChannelAck {
                id,
                user,
                message_id,
            } => {
                if self.me.as_deref() == Some(user.as_str()) {
                    self.mark_read(&id, &message_id);
                    ch.unreads = true;
                }
            }

            // --------------------------------------------------- servers
            EventV1::ServerCreate {
                id,
                server,
                channels,
                emojis,
                voice_states,
            } => {
                for c in channels {
                    self.channels.insert(c.id().to_owned(), c);
                }
                for e in emojis {
                    self.emojis.insert(e.id.clone(), e);
                }
                for v in voice_states {
                    self.set_voice_status(&v.id, v.status);
                    self.voice.insert(v.id.clone(), v.participants);
                }
                self.servers.insert(id, server);
                ch.servers = true;
                ch.channel_list = true;
            }
            EventV1::ServerUpdate { id, data, clear } => {
                if let Some(s) = self.servers.get_mut(&id) {
                    patch::apply(s, &data, &fields::all(&clear, fields::server));
                    ch.servers = true;
                    ch.channel_list = true;
                }
            }
            EventV1::ServerDelete { id } => {
                self.remove_server(&id);
                ch.servers = true;
                ch.channel_list = true;
            }
            EventV1::ServerMemberUpdate { id, data, clear } => {
                let key = (id.server, id.user);
                if let Some(m) = self.members.get_mut(&key) {
                    patch::apply(m, &data, &fields::all(&clear, fields::member));
                    ch.members = true;
                }
            }
            #[allow(deprecated)]
            EventV1::ServerMemberJoin { member, .. } => {
                self.members
                    .insert((member.id.server.clone(), member.id.user.clone()), member);
                ch.members = true;
            }
            EventV1::ServerMemberLeave { id, user, .. } => {
                if self.me.as_deref() == Some(user.as_str()) {
                    self.remove_server(&id);
                    ch.servers = true;
                    ch.channel_list = true;
                } else {
                    self.members.remove(&(id, user));
                }
                ch.members = true;
            }
            EventV1::ServerRoleUpdate {
                id,
                role_id,
                data,
                clear,
            } => {
                if let Some(s) = self.servers.get_mut(&id) {
                    let clears = fields::all(&clear, fields::role);
                    match s.roles.get_mut(&role_id) {
                        Some(role) => {
                            patch::apply(role, &data, &clears);
                        }
                        None => {
                            // a new role: the partial carries every field
                            // (the partial has no `_id`: the id comes with the event)
                            let mut value = serde_json::to_value(&data).unwrap_or_default();
                            if let Some(obj) = value.as_object_mut() {
                                obj.insert("_id".into(), role_id.clone().into());
                                obj.entry("permissions")
                                    .or_insert_with(|| serde_json::json!({ "a": 0, "d": 0 }));
                            }
                            match serde_json::from_value(value) {
                                Ok(role) => {
                                    s.roles.insert(role_id, role);
                                }
                                Err(e) => log::warn!("new role {role_id} not understood: {e}"),
                            }
                        }
                    }
                    ch.servers = true;
                    ch.members = true;
                }
            }
            EventV1::ServerRoleDelete { id, role_id } => {
                if let Some(s) = self.servers.get_mut(&id) {
                    s.roles.remove(&role_id);
                }
                for ((server, _), m) in self.members.iter_mut() {
                    if server == &id {
                        m.roles.retain(|r| r != &role_id);
                    }
                }
                ch.servers = true;
                ch.members = true;
            }
            EventV1::ServerRoleRanksUpdate { id, ranks } => {
                if let Some(s) = self.servers.get_mut(&id) {
                    for (rank, role_id) in ranks.iter().enumerate() {
                        if let Some(role) = s.roles.get_mut(role_id) {
                            role.rank = rank as i64;
                        }
                    }
                    ch.servers = true;
                    ch.members = true;
                }
            }

            // ----------------------------------------------------- users
            EventV1::UserUpdate {
                id, data, clear, ..
            } => {
                if let Some(u) = self.users.get_mut(&id) {
                    patch::apply(u, &data, &fields::all(&clear, fields::user));
                    ch.users = true;
                }
            }
            EventV1::UserRelationship { user, .. } => {
                self.users.insert(user.id.clone(), user);
                ch.users = true;
                ch.relationships = true;
            }
            EventV1::UserSettingsUpdate { update, .. } => {
                for (k, v) in update {
                    self.settings.insert(k, v);
                }
                ch.settings = true;
                ch.servers = true;
            }
            EventV1::UserPlatformWipe { user_id, .. } => {
                for list in self.messages.values_mut() {
                    list.by_id.retain(|_, m| m.author != user_id);
                }
                self.users.remove(&user_id);
                ch.users = true;
                ch.all = true;
            }
            EventV1::EmojiCreate(e) => {
                self.emojis.insert(e.id.clone(), e);
                ch.emojis = true;
            }
            EventV1::EmojiUpdate { id, data } => {
                if let Some(e) = self.emojis.get_mut(&id) {
                    patch::apply(e, &data, &[]);
                    ch.emojis = true;
                }
            }
            EventV1::EmojiDelete { id } => {
                self.emojis.remove(&id);
                ch.emojis = true;
            }

            // ----------------------------------------------------- voice
            EventV1::VoiceChannelJoin { id, state } => {
                let list = self.voice.entry(id).or_default();
                list.retain(|s| s.id != state.id);
                list.push(state);
                ch.voice = true;
            }
            EventV1::VoiceChannelLeave { id, user } => {
                if let Some(list) = self.voice.get_mut(&id) {
                    list.retain(|s| s.id != user);
                    if list.is_empty() {
                        self.voice_status.remove(&id);
                    }
                }
                ch.voice = true;
            }
            EventV1::VoiceChannelMove {
                user,
                from,
                to,
                state,
            } => {
                if let Some(list) = self.voice.get_mut(&from) {
                    list.retain(|s| s.id != user);
                    if list.is_empty() {
                        self.voice_status.remove(&from);
                    }
                }
                let list = self.voice.entry(to).or_default();
                list.retain(|s| s.id != user);
                list.push(state);
                ch.voice = true;
            }
            EventV1::UserVoiceStateUpdate {
                id,
                channel_id,
                data,
            } => {
                if let Some(s) = self
                    .voice
                    .get_mut(&channel_id)
                    .and_then(|l| l.iter_mut().find(|s| s.id == id))
                {
                    patch::apply(s, &data, &[]);
                    ch.voice = true;
                }
            }

            EventV1::VoiceStatusUpdate { id, status, .. } => {
                self.set_voice_status(&id, status);
                ch.voice = true;
            }

            EventV1::Logout => ch.logged_out = true,

            other => {
                *self.unhandled.entry(event_name(&other)).or_default() += 1;
            }
        }
        ch
    }

    fn set_voice_status(&mut self, channel: &str, status: Option<String>) {
        match status.filter(|s| !s.is_empty()) {
            Some(status) => self.voice_status.insert(channel.to_owned(), status),
            None => self.voice_status.remove(channel),
        };
    }

    fn find_message(&mut self, channel: &str, id: &str) -> Option<&mut Message> {
        self.messages
            .get_mut(channel)
            .and_then(|l| l.by_id.get_mut(id))
    }

    fn remove_server(&mut self, id: &str) {
        if let Some(s) = self.servers.remove(id) {
            for c in s.channels {
                self.channels.remove(&c);
                self.messages.remove(&c);
                self.unreads.remove(&c);
            }
        }
        self.members.retain(|(server, _), _| server != id);
    }

    /// Marks a channel read up to a message (our own ack or message).
    pub fn mark_read(&mut self, channel: &str, message: &str) {
        let me = self.me.clone();
        let u = self
            .unreads
            .entry(channel.to_owned())
            .or_insert_with(|| empty_unread(channel, me.as_deref()));
        if u.last_id.as_deref().is_none_or(|l| l < message) {
            u.last_id = Some(message.to_owned());
        }
        u.mentions.retain(|x| x.as_str() > message);
    }

    /// Whether a message is drawn as one for you (`Message.mentioned` on the
    /// web): your name, a role of yours, @everyone or @online.
    pub fn mentioned(&self, m: &Message) -> bool {
        const EVERYONE_OR_ONLINE: u32 = (1 << 2) | (1 << 3);
        m.flags & EVERYONE_OR_ONLINE != 0 || self.mentions_me(m)
    }

    fn mentions_me(&self, m: &Message) -> bool {
        let Some(me) = self.me.as_deref() else {
            return false;
        };
        if m.mentions
            .as_ref()
            .is_some_and(|list| list.iter().any(|x| x == me))
        {
            return true;
        }
        // role mentions
        if let (Some(roles), Some(Channel::TextChannel { server, .. })) =
            (&m.role_mentions, self.channels.get(&m.channel))
            && let Some(member) = self.member(server, me)
        {
            return roles.iter().any(|r| member.roles.contains(r));
        }
        false
    }
}

fn empty_unread(channel: &str, me: Option<&str>) -> ChannelUnread {
    serde_json::from_value(serde_json::json!({
        "_id": { "channel": channel, "user": me.unwrap_or_default() }
    }))
    .expect("unread shape")
}

pub fn last_message_id(c: &Channel) -> Option<&str> {
    match c {
        Channel::DirectMessage {
            last_message_id, ..
        }
        | Channel::Group {
            last_message_id, ..
        }
        | Channel::TextChannel {
            last_message_id, ..
        } => last_message_id.as_deref(),
        _ => None,
    }
}

fn set_last_message_id(c: &mut Channel, id: &str) {
    match c {
        Channel::DirectMessage {
            last_message_id, ..
        }
        | Channel::Group {
            last_message_id, ..
        }
        | Channel::TextChannel {
            last_message_id, ..
        } => *last_message_id = Some(id.to_owned()),
        _ => {}
    }
}

/// Sort key for conversations: last message, else the channel's own id.
fn last_activity(c: &Channel) -> &str {
    last_message_id(c).unwrap_or(c.id())
}

/// The event's `type` name, for the parity counter.
pub fn event_name(e: &EventV1) -> &'static str {
    let v = serde_json::to_value(e).ok();
    let name = v
        .as_ref()
        .and_then(|v| v.get("type"))
        .and_then(|t| t.as_str())
        .unwrap_or("?");
    // Leak once per distinct name: a small fixed set.
    use std::sync::OnceLock;
    static NAMES: OnceLock<parking_lot::Mutex<HashSet<&'static str>>> = OnceLock::new();
    let names = NAMES.get_or_init(Default::default);
    let mut set = names.lock();
    if let Some(n) = set.get(name) {
        return n;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    set.insert(leaked);
    leaked
}

#[cfg(test)]
mod member_sync_tests {
    use super::{MemberSync, Store};

    #[test]
    fn a_member_list_loads_once_per_connection() {
        let mut s = Store::default();
        assert!(s.begin_member_sync("S", false));
        // not twice at the same time
        assert!(!s.begin_member_sync("S", false));
        assert!(!s.begin_member_sync("S", true));
        s.end_member_sync("S", true, true);
        assert_eq!(s.member_sync.get("S"), Some(&MemberSync::Full));
        assert!(!s.needs_member_sync("S", false));
        // a failed load may be tried again
        assert!(s.begin_member_sync("T", false));
        s.end_member_sync("T", true, false);
        assert!(s.needs_member_sync("T", false));
    }

    #[test]
    fn an_online_only_list_is_loaded_in_full_when_asked() {
        let mut s = Store::default();
        assert!(s.begin_member_sync("S", true));
        s.end_member_sync("S", false, true);
        assert_eq!(s.member_sync.get("S"), Some(&MemberSync::Online));
        assert!(!s.needs_member_sync("S", true));
        assert!(s.begin_member_sync("S", false));
    }

    #[test]
    fn an_answer_from_before_a_reconnect_marks_nothing() {
        let mut s = Store::default();
        assert!(s.begin_member_sync("S", false));
        s.member_sync.clear(); // Ready
        s.end_member_sync("S", true, true);
        assert!(s.needs_member_sync("S", false));
    }
}

#[cfg(test)]
mod room_update_tests {
    use super::Store;
    use crate::types::EventV1;
    use zrzur_types::{models::Channel, parse_frame};

    fn room() -> Store {
        let mut s = Store::default();
        let c: Channel = serde_json::from_value(serde_json::json!({
            "channel_type": "TextChannel", "_id": "C", "server": "S", "name": "Maher",
            "voice": { "temporary": "U" }
        }))
        .unwrap();
        s.channels.insert("C".into(), c);
        s
    }

    fn voice(s: &Store) -> serde_json::Value {
        serde_json::to_value(s.channels.get("C").unwrap()).unwrap()["voice"].clone()
    }

    /// (fixV) what the server sends after `PATCH /channels/C/room`: the
    /// room's lock and hidden state reach the store
    #[test]
    fn a_room_lock_from_the_socket_reaches_the_store() {
        let mut s = room();
        let (lock, _) = parse_frame(r#"{"type":"ChannelUpdate","id":"C","data":{"default_permissions":{"a":0,"d":1073741824},"voice":{"temporary":"U","locked":true}},"clear":[]}"#).unwrap();
        s.apply(lock);
        assert_eq!(voice(&s)["locked"], true);
        assert_eq!(voice(&s)["temporary"], "U");
        let (hide, _) = parse_frame(r#"{"type":"ChannelUpdate","id":"C","data":{"default_permissions":{"a":0,"d":1074790400},"voice":{"temporary":"U","locked":true,"hidden":true}},"clear":[]}"#).unwrap();
        s.apply(hide);
        assert_eq!(voice(&s)["hidden"], true);
        // open again: `locked` false is left out, and the override cleared
        let (open, _) = parse_frame(r#"{"type":"ChannelUpdate","id":"C","data":{"voice":{"temporary":"U"}},"clear":["DefaultPermissions"]}"#).unwrap();
        s.apply(open);
        assert!(voice(&s).get("locked").is_none_or(|v| *v == false));
        assert!(voice(&s).get("hidden").is_none_or(|v| *v == false));
    }

    /// (fixV) the route's own answer (the whole channel) as an update
    #[test]
    fn a_room_answer_applies_as_a_channel_update() {
        let mut s = room();
        let mut c = s.channels.get("C").unwrap().clone();
        if let Channel::TextChannel { voice: Some(v), .. } = &mut c {
            v.locked = true;
            v.max_users = Some(4);
        }
        s.apply(EventV1::ChannelCreate(c));
        assert_eq!(voice(&s)["locked"], true);
        assert_eq!(voice(&s)["max_users"], 4);
    }
}
