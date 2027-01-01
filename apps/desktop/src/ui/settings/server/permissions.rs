//! The permission editor of the web's
//! `channel/permissions/ChannelPermissionsEditor.tsx` (with `dangerous.ts`
//! and `Switch.Override`): one list for every place permissions are set
//! (a server's @everyone, a server role, a channel's default / role /
//! member override, a group, a category's default / role override).
//!
//! The editor is a plain state ([`PermEditor`]) kept inside a page view;
//! [`PermEditor::render`] draws it for that view, so the page can join
//! its own form to the same save bar (the role editor's name and colour).

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div,
    px,
};
use gpui::{InteractiveElement as _, StatefulInteractiveElement as _};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_core::permissions::{DEFAULT_PERMISSION_DIRECT_MESSAGE, Perms};
use zrzur_core::routes::Override;
use zrzur_i18n::t;

use super::layout::{SaveBar, Tri, bits, override_switch, success};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{self, Variant, hrow, row};

/// `Props["type"]`: where these permissions live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    ServerDefault {
        server: String,
    },
    ServerRole {
        server: String,
        role: String,
    },
    ChannelDefault {
        channel: String,
    },
    ChannelRole {
        channel: String,
        role: String,
    },
    ChannelMember {
        channel: String,
        user: String,
    },
    Group {
        channel: String,
    },
    CategoryDefault {
        server: String,
        category: String,
    },
    CategoryRole {
        server: String,
        category: String,
        role: String,
    },
}

impl Target {
    fn is_override(&self) -> bool {
        !matches!(self, Target::ServerDefault { .. } | Target::Group { .. })
    }
    fn is_category(&self) -> bool {
        matches!(
            self,
            Target::CategoryDefault { .. } | Target::CategoryRole { .. }
        )
    }
    fn channel(&self) -> Option<&str> {
        match self {
            Target::ChannelDefault { channel }
            | Target::ChannelRole { channel, .. }
            | Target::ChannelMember { channel, .. }
            | Target::Group { channel } => Some(channel),
            _ => None,
        }
    }
}

/// The context the descriptions are chosen for (`Context`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ctx {
    Server,
    TextChannel,
    Group,
}

/// What [`PermEditor::render`] needs from the store.
#[derive(Clone, Copy)]
pub struct PermInfo {
    ctx: Ctx,
    kind: Option<Kind>,
    mine: u64,
}

/// What kind of channel the overrides are on (`channelKind()`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Voice,
    Forum,
}

/// One entry of `Permissions`: heading, key, bit, title, descriptions by
/// context (`Any` last), the category and role wordings.
struct Entry {
    heading: &'static str,
    key: &'static str,
    bit: u64,
    title: &'static str,
    server: Option<&'static str>,
    text: Option<&'static str>,
    group: Option<&'static str>,
    any: Option<&'static str>,
    category: Option<&'static str>,
    role: Option<&'static str>,
}

const fn en(heading: &'static str, key: &'static str, bit: u64, title: &'static str) -> Entry {
    Entry {
        heading,
        key,
        bit,
        title,
        server: None,
        text: None,
        group: None,
        any: None,
        category: None,
        role: None,
    }
}

macro_rules! e {
    ($h:expr, $k:expr, $b:expr, $t:expr $(, $f:ident = $v:expr)* $(,)?) => {{
        #[allow(unused_mut)]
        let mut x = en($h, $k, 1u64 << $b, $t);
        $( x.$f = Some($v); )*
        x
    }};
}

fn entries() -> Vec<Entry> {
    vec![
        e!(
            "Admin",
            "Administrator",
            46,
            "Administrator",
            server = "Every right in every channel, private ones too, whatever their settings say. Only an administrator or the owner can give it."
        ),
        e!(
            "",
            "ManageChannel",
            0,
            "Manage channel",
            group = "Edit group name and description",
            any = "Edit and delete channel"
        ),
        e!(
            "",
            "ManageServer",
            1,
            "Manage server",
            server = "Edit the server's information and settings"
        ),
        e!(
            "",
            "ManagePermissions",
            2,
            "Manage permissions",
            group = "Whether other users can edit these settings",
            text = "Edit channel-specific role and default permissions",
            server = "Edit any permissions on the server"
        ),
        e!(
            "",
            "ManageRole",
            3,
            "Manage roles",
            server = "Create and edit server roles"
        ),
        e!(
            "",
            "ManageCustomisation",
            4,
            "Manage customisation",
            server = "Create server emoji"
        ),
        e!(
            "",
            "ManageStickers",
            5,
            "Manage stickers",
            server = "Add and remove the server's stickers"
        ),
        e!(
            "Members",
            "KickMembers",
            6,
            "Kick members",
            server = "Kick lower-ranking members from the server"
        ),
        e!(
            "",
            "BanMembers",
            7,
            "Ban members",
            server = "Ban lower-ranking members from the server"
        ),
        e!(
            "",
            "TimeoutMembers",
            8,
            "Timeout members",
            server = "Temporarily prevent lower-ranking members from interacting"
        ),
        e!(
            "",
            "AssignRoles",
            9,
            "Assign roles",
            server = "Assign lower-ranked roles to lower-ranking members"
        ),
        e!(
            "",
            "ManageJoinRequests",
            42,
            "Manage join requests",
            server = "Approve or reject people who ask to join a private server"
        ),
        e!(
            "",
            "ViewAuditLogs",
            40,
            "View audit log",
            server = "See who changed what on the server"
        ),
        e!(
            "",
            "ChangeNickname",
            10,
            "Change nickname",
            server = "Change own nickname"
        ),
        e!(
            "",
            "ManageNicknames",
            11,
            "Manage nicknames",
            server = "Change other members' nicknames"
        ),
        e!(
            "",
            "ChangeAvavar",
            12,
            "Change avatar",
            server = "Change own avatar"
        ),
        e!(
            "",
            "RemoveAvatars",
            13,
            "Remove avatars",
            server = "Remove other members' avatars"
        ),
        e!(
            "Channels",
            "ViewChannel",
            20,
            "View channel",
            text = "Able to access this channel",
            server = "Able to access channels on this server",
            role = "Allow: this role also sees private channels, unless a channel denies it. Default: only the channels everyone sees."
        ),
        e!(
            "",
            "ReadMessageHistory",
            21,
            "Read message history",
            text = "Read past messages sent in channel",
            server = "Read past messages sent in channels"
        ),
        e!(
            "",
            "SendMessage",
            22,
            "Send messages",
            group = "Send messages in channel",
            text = "Send messages in channel",
            server = "Send messages in channels"
        ),
        e!(
            "",
            "ManageMessages",
            23,
            "Manage messages",
            group = "Delete and pin messages sent by other members",
            text = "Delete and pin messages sent by other members",
            server = "Delete and pin messages sent by other members"
        ),
        e!(
            "",
            "ManageWebhooks",
            24,
            "Manage webhooks",
            group = "Create and edit webhooks",
            text = "Create and edit webhooks",
            server = "Create and edit webhooks"
        ),
        e!(
            "",
            "InviteOthers",
            25,
            "Invite others",
            group = "Add new members to the group",
            any = "Create invites for others to use"
        ),
        e!(
            "Messaging",
            "SendEmbeds",
            26,
            "Send embeds",
            any = "Send embedded content such as link embeds or custom embeds"
        ),
        e!(
            "",
            "UploadFiles",
            27,
            "Upload files",
            any = "Send attachments to chat"
        ),
        e!(
            "",
            "Masquerade",
            28,
            "Masquerade",
            any = "Allow members to change name and avatar per-message"
        ),
        e!(
            "",
            "React",
            29,
            "React",
            any = "React to messages with emoji"
        ),
        e!(
            "",
            "CreatePolls",
            50,
            "Create polls",
            any = "Start a poll for others to vote on"
        ),
        e!(
            "",
            "UseExternalEmojis",
            41,
            "Use emojis from other servers",
            any = "Send and react with custom emojis from other servers"
        ),
        e!(
            "",
            "BypassSlowmode",
            39,
            "Bypass slowmode",
            server = "Bypasses slowmode in channels",
            text = "Bypasses slowmode in channels"
        ),
        e!(
            "Threads and forums",
            "CreateThreads",
            43,
            "Create threads",
            text = "Start threads in this channel",
            server = "Start threads in the text channels of this server",
            category = "Start threads in the text channels of this category"
        ),
        e!(
            "",
            "SendMessageInThreads",
            44,
            "Send messages in threads",
            text = "Write in the threads and posts of this channel",
            server = "Write in the threads and forum posts of this server",
            category = "Write in the threads and forum posts of this category"
        ),
        e!(
            "",
            "CreateForumPosts",
            45,
            "Create forum posts",
            text = "Start posts in this forum",
            server = "Start posts in the forums of this server",
            category = "Start posts in the forums of this category"
        ),
        e!(
            "Voice",
            "Connect",
            30,
            "Connect",
            text = "Connect to voice channel",
            server = "Connect to voice channel"
        ),
        e!(
            "",
            "Speak",
            31,
            "Speak",
            text = "Able to speak in voice call",
            server = "Able to speak in voice call"
        ),
        e!(
            "",
            "Video",
            32,
            "Video",
            text = "Share camera or screen in voice call",
            server = "Share camera or screen in voice call"
        ),
        e!(
            "",
            "MuteMembers",
            33,
            "Mute members",
            text = "Mute lower-ranking members in voice call",
            server = "Mute lower-ranking members in voice call"
        ),
        e!(
            "",
            "DeafenMembers",
            34,
            "Deafen members",
            text = "Deafen lower-ranking members in voice call",
            server = "Deafen lower-ranking members in voice call"
        ),
        e!(
            "",
            "MoveMembers",
            35,
            "Move members",
            text = "Move members between voice channels",
            server = "Move members between voice channels"
        ),
        e!(
            "",
            "Listen",
            36,
            "Listen",
            text = "Hear other people and see their video",
            server = "Hear other people and see their video"
        ),
        e!(
            "",
            "UseSoundboard",
            47,
            "Use soundboard",
            text = "Play the server's sounds in a voice call",
            server = "Play the server's sounds in a voice call"
        ),
        e!(
            "",
            "ManageSoundboard",
            48,
            "Manage soundboard",
            server = "Add and remove the server's sounds"
        ),
        e!(
            "",
            "ManageEvents",
            49,
            "Manage events",
            server = "Plan events and change or cancel every event of the server"
        ),
        e!(
            "",
            "ManageTournaments",
            51,
            "Manage tournaments",
            server = "Create, edit, seed and run tournaments, and approve or turn away players"
        ),
        e!(
            "Mentions",
            "MentionEveryone",
            37,
            "Mention everyone",
            any = "Mention everyone and online members inside the server"
        ),
        e!(
            "",
            "MentionRoles",
            38,
            "Mention roles",
            any = "Mention specific roles"
        ),
    ]
}

/// `dangerous.ts`
const DANGEROUS: &[&str] = &[
    "Administrator",
    "ManageServer",
    "ManagePermissions",
    "ManageRole",
    "BanMembers",
];

fn is_dangerous(key: &str) -> bool {
    DANGEROUS.contains(&key)
}

/// Manage server, permissions and roles together: close to full control.
pub fn is_admin_like(allow: u64) -> bool {
    let admin = bits::MANAGE_SERVER | bits::MANAGE_PERMISSIONS | bits::MANAGE_ROLE;
    allow & admin == admin
}

pub fn is_administrator(allow: u64) -> bool {
    allow & bits::ADMINISTRATOR == bits::ADMINISTRATOR
}

fn field(o: Option<&zrzur_core::types::permissions::OverrideField>) -> (u64, u64) {
    o.map(|f| (f.a as u64, f.d as u64)).unwrap_or((0, 0))
}

/// The editor's state: what is stored (`currentValue()`) and what is
/// being edited (`value`).
pub struct PermEditor {
    pub target: Target,
    base: (u64, u64),
    pub value: (u64, u64),
    pub pending: bool,
    pub error: Option<String>,
}

impl PermEditor {
    pub fn new(target: Target, s: &AppState) -> Self {
        let base = Self::current(&target, s);
        Self {
            target,
            base,
            value: base,
            pending: false,
            error: None,
        }
    }

    /// `currentValue()`: the stored [allow, deny].
    fn current(target: &Target, s: &AppState) -> (u64, u64) {
        let store = &s.store;
        match target {
            Target::ServerDefault { server } => (
                store
                    .servers
                    .get(server)
                    .map(|v| v.default_permissions as u64)
                    .unwrap_or(0),
                0,
            ),
            Target::ServerRole { server, role } => store
                .servers
                .get(server)
                .and_then(|v| v.roles.get(role))
                .map(|r| (r.permissions.a as u64, r.permissions.d as u64))
                .unwrap_or((0, 0)),
            Target::ChannelDefault { channel } | Target::ChannelRole { channel, .. } => {
                let Some(v0::Channel::TextChannel {
                    server,
                    default_permissions,
                    role_permissions,
                    permissions_synced,
                    parent,
                    ..
                }) = store.channels.get(channel)
                else {
                    return (0, 0);
                };
                // synced with its category: the category's overrides
                let category = if *permissions_synced {
                    store
                        .servers
                        .get(server)
                        .and_then(|sv| sv.categories.as_ref())
                        .and_then(|cats| {
                            cats.iter().find(|c| {
                                parent
                                    .as_ref()
                                    .map(|p| p == &c.id)
                                    .unwrap_or_else(|| c.channels.contains(channel))
                            })
                        })
                } else {
                    None
                };
                match (target, category) {
                    (Target::ChannelDefault { .. }, Some(c)) => {
                        field(c.default_permissions.as_ref())
                    }
                    (Target::ChannelRole { role, .. }, Some(c)) => {
                        field(c.role_permissions.get(role))
                    }
                    (Target::ChannelDefault { .. }, None) => field(default_permissions.as_ref()),
                    (Target::ChannelRole { role, .. }, None) => field(role_permissions.get(role)),
                    _ => (0, 0),
                }
            }
            Target::ChannelMember { channel, user } => match store.channels.get(channel) {
                Some(v0::Channel::TextChannel {
                    member_permissions, ..
                }) => field(member_permissions.get(user)),
                _ => (0, 0),
            },
            Target::Group { channel } => match store.channels.get(channel) {
                Some(v0::Channel::Group { permissions, .. }) => (
                    permissions
                        .map(|p| p as u64)
                        .unwrap_or(*DEFAULT_PERMISSION_DIRECT_MESSAGE),
                    0,
                ),
                _ => (*DEFAULT_PERMISSION_DIRECT_MESSAGE, 0),
            },
            Target::CategoryDefault { server, category }
            | Target::CategoryRole {
                server, category, ..
            } => {
                let cat = store
                    .servers
                    .get(server)
                    .and_then(|sv| sv.categories.as_ref())
                    .and_then(|c| c.iter().find(|c| &c.id == category));
                match target {
                    Target::CategoryDefault { .. } => {
                        field(cat.and_then(|c| c.default_permissions.as_ref()))
                    }
                    Target::CategoryRole { role, .. } => {
                        field(cat.and_then(|c| c.role_permissions.get(role)))
                    }
                    _ => (0, 0),
                }
            }
        }
    }

    /// Follows the stored value while nothing is edited.
    pub fn sync(&mut self, s: &AppState) {
        let now = Self::current(&self.target, s);
        if now != self.base {
            if self.value == self.base {
                self.value = now;
            }
            self.base = now;
        }
    }

    /// `unsavedChanges()`
    pub fn dirty(&self) -> bool {
        self.value != self.base
    }

    pub fn reset(&mut self) {
        self.value = self.base;
        self.error = None;
    }

    /// `savePermissions()`: the API call for the edited value.
    pub fn save_call(
        &self,
    ) -> impl FnOnce(
        zrzur_core::Api,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<(), zrzur_core::ApiError>> + Send>,
    > {
        let target = self.target.clone();
        let (allow, deny) = self.value;
        move |api: zrzur_core::Api| {
            Box::pin(async move {
                let ov = Override { allow, deny };
                match target {
                    Target::ServerDefault { server } => api
                        .set_default_permissions(&server, allow)
                        .await
                        .map(|_| ()),
                    Target::ServerRole { server, role } => api
                        .set_role_permissions(&server, &role, ov)
                        .await
                        .map(|_| ()),
                    Target::ChannelDefault { channel } => {
                        let body = json!({ "permissions": { "allow": allow, "deny": deny } });
                        api.put_channel_default_permissions(&channel, &body).await
                    }
                    Target::ChannelRole { channel, role } => api
                        .set_channel_role_permissions(&channel, &role, ov)
                        .await
                        .map(|_| ()),
                    Target::ChannelMember { channel, user } => api
                        .set_channel_member_permissions(&channel, &user, ov)
                        .await
                        .map(|_| ()),
                    Target::Group { channel } => {
                        let body = json!({ "permissions": allow });
                        api.put_channel_default_permissions(&channel, &body).await
                    }
                    Target::CategoryDefault { server, category } => {
                        let body = json!({ "permissions": { "allow": allow, "deny": deny } });
                        api.put_category_permissions(&server, &category, None, &body)
                            .await
                    }
                    Target::CategoryRole {
                        server,
                        category,
                        role,
                    } => {
                        let body = json!({ "permissions": { "allow": allow, "deny": deny } });
                        api.put_category_permissions(&server, &category, Some(&role), &body)
                            .await
                    }
                }
            })
        }
    }

    fn context(&self, s: &AppState) -> (Ctx, Option<Kind>) {
        if self.target.is_category() {
            return (Ctx::TextChannel, None);
        }
        match self.target.channel().and_then(|c| s.store.channels.get(c)) {
            Some(v0::Channel::Group { .. }) => (Ctx::Group, None),
            Some(v0::Channel::TextChannel { voice, forum, .. }) => {
                let kind = if voice.is_some() {
                    Kind::Voice
                } else if forum.is_some() {
                    Kind::Forum
                } else {
                    Kind::Text
                };
                (Ctx::TextChannel, Some(kind))
            }
            Some(_) => (Ctx::TextChannel, Some(Kind::Text)),
            None => (Ctx::Server, None),
        }
    }

    /// `description(entry)`: the wording here, or `None` to leave it out.
    fn description(&self, e: &Entry, ctx: Ctx, kind: Option<Kind>) -> Option<&'static str> {
        if (e.key == "CreateThreads" && kind == Some(Kind::Forum))
            || (e.key == "CreateForumPosts" && kind == Some(Kind::Text))
            || (e.category.is_some() && kind == Some(Kind::Voice))
        {
            return None;
        }
        if e.category.is_some() && self.target.is_category() {
            return e.category;
        }
        let role = matches!(self.target, Target::ServerRole { .. });
        if e.key == "Administrator" && !role {
            return None;
        }
        if e.role.is_some() && role {
            return e.role;
        }
        match ctx {
            Ctx::Server => e.server,
            Ctx::TextChannel => e.text,
            Ctx::Group => e.group,
        }
        .or(e.any)
    }

    /// What the editor needs from the store, read before drawing.
    pub fn info(&self, s: &AppState) -> PermInfo {
        let (ctx, kind) = self.context(s);
        PermInfo {
            ctx,
            kind,
            mine: self.mine(s),
        }
    }

    /// Your own permission bits where these are set (`context.permission`).
    fn mine(&self, s: &AppState) -> u64 {
        let perms = Perms::new(&s.store);
        match &self.target {
            Target::ServerDefault { server }
            | Target::ServerRole { server, .. }
            | Target::CategoryDefault { server, .. }
            | Target::CategoryRole { server, .. } => perms.server(server),
            other => perms.channel(other.channel().unwrap_or_default()),
        }
    }

    /// The editor: the legend, the administrator notes, the headed lists
    /// and the save bar. `get` finds this editor inside the page view;
    /// `extra` is the page's own form on the same bar (dirty, can save).
    pub fn render<V: 'static>(
        &self,
        p: &Palette,
        info: PermInfo,
        id: &str,
        get: fn(&mut V) -> &mut PermEditor,
        extra_dirty: bool,
        extra_can_save: bool,
        save_label: Option<String>,
        on_save: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
        on_reset: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
        cx: &mut Context<V>,
    ) -> AnyElement {
        let PermInfo { ctx, kind, mine } = info;
        let is_override = self.target.is_override();
        let (allow, deny) = self.value;
        let mut col = v_flex().w_full().gap(px(32.));

        if is_override {
            let item = |icon: L, colour: gpui::Hsla, label: String| {
                hrow()
                    .gap(px(6.))
                    .items_center()
                    .child(Icon::new(icon).size(px(14.)).text_color(colour))
                    .child(label)
            };
            col = col.child(
                hrow()
                    .flex_wrap()
                    .gap_x(px(16.))
                    .gap_y(px(6.))
                    .text_size(px(12.))
                    .text_color(p.fg_muted)
                    .child(item(L::Check, success(), t("Allow").into_owned()))
                    .child(item(
                        L::Minus,
                        parts::icon_muted(),
                        t("Default (inherit)").into_owned(),
                    ))
                    .child(item(L::X, p.error, t("Deny").into_owned())),
            );
        }

        if is_administrator(allow) {
            col = col.child(
                parts::untitled()
                    .row(
                        row(SharedString::from(format!("{id}-admin")), t("This role can do everything in the server").into_owned())
                            .icon(L::CircleAlert)
                            .description(t("Its members see every channel and have every right, except what only the owner can do.").into_owned()),
                    )
                    .render(p),
            );
        } else if is_admin_like(allow) {
            let mut sec = parts::untitled().row(
                row(
                    SharedString::from(format!("{id}-adminlike")),
                    t("This can change almost anything in the server").into_owned(),
                )
                .icon(L::CircleAlert)
                .description(
                    t("Manage server, permissions and roles together are close to full control.")
                        .into_owned(),
                ),
            );
            let view = bits::VIEW_CHANNEL;
            if matches!(self.target, Target::ServerRole { .. })
                && allow & view != view
                && deny & view != view
            {
                sec = sec.row(
                    row(SharedString::from(format!("{id}-private")), t("It doesn't see private channels yet").into_owned())
                        .icon(L::Lock)
                        .description(t("View channel is on Default. Allow it so this role sees every channel, private ones too.").into_owned())
                        .control(parts::button(p, SharedString::from(format!("{id}-allow-view")), t("Allow View channel").into_owned(), Variant::Tonal).on_click(
                            cx.listener(move |v, _, _, cx| {
                                let ed = get(v);
                                ed.value = (ed.value.0 | view, ed.value.1 & !view);
                                cx.notify();
                            }),
                        )),
                );
            }
            col = col.child(sec.render(p));
        }

        // headed groups, keeping only the entries that apply here
        let mut groups: Vec<(&'static str, Vec<(Entry, &'static str)>)> = vec![];
        for e in entries() {
            if !e.heading.is_empty() || groups.is_empty() {
                groups.push((e.heading, vec![]));
            }
            if let Some(d) = self.description(&e, ctx, kind) {
                groups.last_mut().expect("group").1.push((e, d));
            }
        }
        for (heading, list) in groups.into_iter().filter(|g| !g.1.is_empty()) {
            let mut sec = parts::section(if heading.is_empty() {
                String::new()
            } else {
                t(heading).into_owned()
            });
            for (e, desc) in list {
                let bit = e.bit;
                let have = mine & bit == bit;
                let on = allow & bit == bit;
                let mut description = v_flex().child(t(desc).into_owned());
                if is_dangerous(e.key) && on {
                    description = description.child(
                        div()
                            .mt(px(2.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.warning)
                            .child(crate::ui::dir_text::says(t(
                                "Powerful: give it only to people you trust.",
                            ))),
                    );
                }
                let rid = SharedString::from(format!("{id}-perm-{}", e.key));
                let mut r = row(rid, t(e.title).into_owned())
                    .description_el(description)
                    .disabled(!have);
                if is_override {
                    let value = if on {
                        Tri::Allow
                    } else if deny & bit == bit {
                        Tri::Deny
                    } else {
                        Tri::Neutral
                    };
                    let entity = cx.entity().downgrade();
                    r = r.control(override_switch(
                        p,
                        &format!("{id}-sw-{}", e.key),
                        value,
                        !have,
                        move |target, _, cx| {
                            let _ = entity.update(cx, |v, cx| {
                                let ed = get(v);
                                let (mut a, mut d) = (ed.value.0 & !bit, ed.value.1 & !bit);
                                match target {
                                    Tri::Allow => a |= bit,
                                    Tri::Deny => d |= bit,
                                    Tri::Neutral => {}
                                }
                                ed.value = (a, d);
                                cx.notify();
                            });
                        },
                    ));
                } else {
                    let entity = cx.entity().downgrade();
                    let flip = move |cx: &mut gpui::App| {
                        let _ = entity.update(cx, |v, cx| {
                            let ed = get(v);
                            ed.value.0 ^= bit;
                            cx.notify();
                        });
                    };
                    let flip2 = flip.clone();
                    r = r.on_click(move |_, cx| flip(cx)).control(
                        parts::toggle(
                            p,
                            SharedString::from(format!("{id}-tg-{}", e.key)),
                            on,
                            move |_, _, cx| flip2(cx),
                        )
                        .when_disabled(!have),
                    );
                }
                sec = sec.row(r);
            }
            col = col.child(sec.render(p));
        }

        let show = self.dirty() || extra_dirty;
        let mut bar = SaveBar::new(show)
            .saving(self.pending)
            .error(self.error.clone())
            .can_save(!(extra_dirty && !extra_can_save));
        if let Some(l) = save_label {
            bar = bar.label(l);
        }
        let entity = cx.entity().downgrade();
        let entity2 = entity.clone();
        let on_save = std::rc::Rc::new(on_save);
        let on_reset = std::rc::Rc::new(on_reset);
        if let Some(bar) = bar.render(
            p,
            id,
            move |w, cx| {
                let f = on_reset.clone();
                let _ = entity.update(cx, |v, cx| f(v, w, cx));
            },
            move |w, cx| {
                let f = on_save.clone();
                let _ = entity2.update(cx, |v, cx| f(v, w, cx));
            },
        ) {
            col = col.child(bar);
        }
        col.into_any_element()
    }
}

/// A disabled toggle: shown, not clickable.
trait WhenDisabled {
    fn when_disabled(self, off: bool) -> gpui::AnyElement;
}

impl WhenDisabled for gpui::Stateful<gpui::Div> {
    fn when_disabled(self, off: bool) -> gpui::AnyElement {
        if off {
            div()
                .opacity(0.5)
                .child(self)
                .child(div().absolute().size_full().occlude())
                .relative()
                .into_any_element()
        } else {
            self.into_any_element()
        }
    }
}

/// Runs a page's permission save: the page's own form first (when dirty),
/// then the permissions (`save()`).
pub fn save<V: 'static>(
    state: &gpui::Entity<AppState>,
    get: fn(&mut V) -> &mut PermEditor,
    view: &mut V,
    cx: &mut Context<V>,
) {
    let ed = get(view);
    if ed.pending || !ed.dirty() {
        return;
    }
    ed.pending = true;
    ed.error = None;
    let call = ed.save_call();
    cx.notify();
    crate::ui::api_call(
        state,
        cx,
        move |api| call(api),
        move |v: &mut V, r, cx| {
            let ed = get(v);
            ed.pending = false;
            match r {
                Ok(()) => ed.base = ed.value,
                Err(e) => ed.error = Some(e),
            }
            cx.notify();
        },
    );
}
