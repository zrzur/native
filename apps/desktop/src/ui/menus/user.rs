//! `UserContextMenu.tsx`: the menu of a person (member list, message author,
//! DM row, voice tile, profile's "more" button).

use std::rc::Rc;

use gpui::{App, Entity, Pixels, Point, Window};
use zrzur_core::models as v0;
use zrzur_core::permissions::Permission as P;
use zrzur_i18n::t;

use super::hooks::{self, Dialog};
use super::shared::{self, apps_entries, notification_entries, pin_entry};
use super::{Build, Entry, Item, Menu, copy, open_at, perm, prefs};
use crate::state::{AppState, Relation};

/// "Mention": puts the person's mention into the composer (the chat view's).
pub type Mention = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What the menu is about (the web's props).
#[derive(Clone, Default)]
pub struct UserMenuTarget {
    pub user: String,
    /// The server the person is a member of here (`member`), if any
    pub server: Option<String>,
    /// `channel`: the DM or group row, or the message's channel
    pub channel: Option<String>,
    /// `contextMessage`: the message the menu was opened from
    pub context_message: Option<String>,
    /// `inVoice`: opened on a voice tile
    pub in_voice: bool,
    /// `isScreenshare`: opened on a shared screen
    pub is_screenshare: bool,
    /// `fromProfile`: opened from a profile's "more" button
    pub from_profile: bool,
    /// "Mention" (needs the composer)
    pub mention: Option<Mention>,
}

/// Opens it at `at`. Official accounts have no menu but a DM's pin and
/// notifications; a person whose account is not loaded has none.
pub fn open_user_menu(
    state: &Entity<AppState>,
    target: UserMenuTarget,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    prefs::ensure(state, cx);
    let st = state.clone();
    let build: Build = Rc::new(move |_, cx| Menu::new(entries(&st, &target, cx)));
    open_at(at, Some(state), build, window, cx);
}

fn in_timeout(member: &v0::Member) -> bool {
    member
        .timeout
        .as_ref()
        .is_some_and(|t| t.to_unix_timestamp_ms() > chrono::Utc::now().timestamp_millis())
}

fn entries(state: &Entity<AppState>, target: &UserMenuTarget, cx: &mut App) -> Vec<Entry> {
    let s = state.read(cx);
    let Some(user) = s.store.user(&target.user).cloned() else {
        return vec![];
    };
    let me = s.store.me.clone().unwrap_or_default();
    let is_self = user.id == me;
    let uid = user.id.clone();
    let channel = target
        .channel
        .as_ref()
        .and_then(|c| s.store.channels.get(c))
        .cloned();
    let is_dm = matches!(channel, Some(v0::Channel::DirectMessage { .. }));
    let member = target
        .server
        .as_ref()
        .and_then(|sv| s.store.member(sv, &uid))
        .cloned();
    let server = target.server.clone().filter(|_| member.is_some());
    let mut out: Vec<Entry> = Vec::new();

    // official accounts: the conversation can only be muted
    if user.official {
        if let (true, Some(c)) = (is_dm, &channel) {
            out.push(pin_entry(state, c.id(), cx));
            out.extend(notification_entries(state, c, cx));
        }
        return out;
    }

    // Voice controls
    if target.in_voice && !is_self && !target.is_screenshare {
        let (u1, u2) = (uid.clone(), uid.clone());
        out.push(shared::volume_entry(
            "user-volume",
            &uid,
            t("Volume").into_owned().into(),
            move |cx| shared::user_volume(&u1, cx),
            move |v, cx| shared::set_user_volume(&u2, v, cx),
        ));
        let muted = shared::user_muted(&uid);
        let u = uid.clone();
        out.push(
            Item::new("user-mute", t("Mute").into_owned())
                .filled_icon("mic_off", muted)
                .action(if muted {
                    "check_box"
                } else {
                    "check_box_outline_blank"
                })
                .keep_open()
                .on(move |_, cx| {
                    shared::set_user_muted(&u, !muted, cx);
                    super::refresh(cx);
                })
                .into(),
        );
        out.push(Entry::Divider);
    }
    if target.is_screenshare && !is_self {
        let (u1, u2) = (uid.clone(), uid.clone());
        out.push(shared::volume_entry(
            "stream-volume",
            &uid,
            t("Screen share volume").into_owned().into(),
            move |cx| shared::stream_volume(&u1, cx),
            move |v, cx| shared::set_stream_volume(&u2, v, cx),
        ));
        let muted = shared::stream_muted(&uid, cx);
        let u = uid.clone();
        out.push(
            Item::new("stream-mute", t("Mute screen share").into_owned())
                .filled_icon("mic_off", muted)
                .action(if muted {
                    "check_box"
                } else {
                    "check_box_outline_blank"
                })
                .keep_open()
                .on(move |_, cx| {
                    crate::voice::toggle_stream_sound(&u, cx);
                    super::refresh(cx);
                })
                .into(),
        );
        out.push(Entry::Divider);
    }

    // Quick actions: Profile, Message, Mention
    if !crate::ui::profile::is_open_for(&uid, cx) {
        let (st, u, sv) = (state.clone(), uid.clone(), server.clone());
        out.push(
            Item::new(
                "profile",
                if target.from_profile {
                    t("View full profile")
                } else {
                    t("Profile")
                }
                .into_owned(),
            )
            .icon("account_circle")
            .on(move |w, cx| {
                hooks::open(
                    Dialog::UserProfile {
                        user: u.clone(),
                        server: sv.clone(),
                    },
                    w,
                    cx,
                    &st,
                )
            })
            .into(),
        );
    }
    if target.from_profile && is_self {
        let (st, sv) = (state.clone(), server.clone());
        let me2 = me.clone();
        out.push(
            Item::new("edit-profile", t("Edit profile").into_owned())
                .icon("edit")
                .on(move |w, cx| match &sv {
                    Some(sv) => hooks::open(
                        Dialog::ServerIdentity {
                            server: sv.clone(),
                            user: me2.clone(),
                        },
                        w,
                        cx,
                        &st,
                    ),
                    None => hooks::open(Dialog::UserSettingsProfile, w, cx, &st),
                })
                .into(),
        );
    }
    let friend = user.relationship == v0::RelationshipStatus::Friend;
    if friend || user.bot.is_some() || (!is_self && target.from_profile) {
        let (st, u) = (state.clone(), uid.clone());
        out.push(
            Item::new("message", t("Message").into_owned())
                .icon("chat")
                .on(move |_, cx| st.update(cx, |s, cx| s.open_dm(&u, cx)))
                .into(),
        );
    }
    if matches!(channel, Some(v0::Channel::TextChannel { .. }))
        && let Some(mention) = target.mention.clone()
    {
        let u = uid.clone();
        out.push(
            Item::new("mention", t("Mention").into_owned())
                .icon("alternate_email")
                .on(move |w, cx| mention(&u, w, cx))
                .into(),
        );
    }
    {
        let channel_for_apps = target
            .context_message
            .as_ref()
            .and(target.channel.clone())
            .or(target.channel.clone())
            .or_else(|| s.current_channel());
        let server_for_apps = target
            .server
            .clone()
            .or_else(|| s.current_server().map(str::to_owned));
        if let Some(apps) = apps_entries(
            state,
            "User",
            server_for_apps.as_deref(),
            channel_for_apps.as_deref(),
            &uid,
            cx,
        ) {
            out.push(apps);
        }
    }
    let s = state.read(cx);

    // DM-specific section
    if is_dm && let Some(c) = &channel {
        out.push(Entry::Divider);
        out.push(pin_entry(state, c.id(), cx));
        let (st, cid) = (state.clone(), c.id().to_owned());
        out.push(
            Item::new("close-dm", t("Close chat").into_owned())
                .icon("close")
                .destructive()
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::DeleteChannel {
                            channel: cid.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
        out.extend(notification_entries(state, c, cx));
    }

    // Server identity and roles
    let (can_edit_identity, can_edit_roles, can_timeout, can_kick, can_ban) = match &server {
        Some(sv) => {
            let inferior = perm::inferior_to_me(s, sv, &uid);
            let have = |p: P| perm::server(s, sv, p);
            (
                if is_self {
                    have(P::ChangeNickname) || have(P::ChangeAvatar)
                } else {
                    (have(P::ManageNicknames) || have(P::RemoveAvatars)) && inferior
                },
                perm::is_owner(s, sv) || (have(P::AssignRoles) && (is_self || inferior)),
                !is_self && have(P::TimeoutMembers) && inferior,
                !is_self && have(P::KickMembers) && inferior,
                !is_self && have(P::BanMembers) && inferior,
            )
        }
        None => (false, false, false, false, false),
    };
    let show_identity = can_edit_identity && !(target.from_profile && is_self);
    if show_identity || can_edit_roles {
        out.push(Entry::Divider);
        if show_identity && let Some(sv) = &server {
            let (st, sv, u) = (state.clone(), sv.clone(), uid.clone());
            out.push(
                Item::new(
                    "edit-identity",
                    if is_self {
                        t("Edit your identity")
                    } else {
                        t("Edit identity")
                    }
                    .into_owned(),
                )
                .icon("user-edit")
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::ServerIdentity {
                            server: sv.clone(),
                            user: u.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
            );
        }
        if can_edit_roles && let Some(sv) = &server {
            let (st, sv, u) = (state.clone(), sv.clone(), uid.clone());
            out.push(
                Item::new("edit-roles", t("Edit roles").into_owned())
                    .icon("assignment_ind")
                    .on(move |w, cx| {
                        hooks::open(
                            Dialog::UserProfileRoles {
                                server: sv.clone(),
                                user: u.clone(),
                            },
                            w,
                            cx,
                            &st,
                        )
                    })
                    .into(),
            );
        }
    }

    // Social: friend requests
    use v0::RelationshipStatus as R;
    let rel = user.relationship.clone();
    if !is_self && user.bot.is_none() && matches!(rel, R::None | R::Incoming | R::Outgoing) {
        out.push(Entry::Divider);
        let tag = format!("{}#{}", user.username, user.discriminator);
        match rel {
            R::None => {
                let (st, tag) = (state.clone(), tag.clone());
                out.push(
                    Item::new("add-friend", t("Add friend").into_owned())
                        .icon("person_add_alt")
                        .on(move |_, cx| {
                            st.update(cx, |s, cx| s.relation(Relation::Request, &tag, cx))
                        })
                        .into(),
                );
            }
            R::Incoming => {
                let (st, u) = (state.clone(), uid.clone());
                out.push(
                    Item::new("accept-friend", t("Accept friend request").into_owned())
                        .icon("person_add_alt")
                        .on(move |_, cx| {
                            st.update(cx, |s, cx| s.relation(Relation::Accept, &u, cx))
                        })
                        .into(),
                );
                let (st, u) = (state.clone(), uid.clone());
                out.push(
                    Item::new("reject-friend", t("Reject friend request").into_owned())
                        .icon("cancel")
                        .destructive()
                        .on(move |_, cx| {
                            st.update(cx, |s, cx| s.relation(Relation::Remove, &u, cx))
                        })
                        .into(),
                );
            }
            _ => {
                let (st, u) = (state.clone(), uid.clone());
                out.push(
                    Item::new("cancel-friend", t("Cancel friend request").into_owned())
                        .icon("cancel")
                        .destructive()
                        .on(move |_, cx| {
                            st.update(cx, |s, cx| s.relation(Relation::Remove, &u, cx))
                        })
                        .into(),
                );
            }
        }
    }

    // Moderation: remove from group, timeout, kick, ban
    let can_remove_from_group = match &channel {
        // (lane features) not in a team chat: its members follow the team
        Some(v0::Channel::Group { owner, id, .. }) if !crate::ui::avatar::is_team_chat(id) => {
            !is_self && *owner != uid && (perm::channel(s, id, P::ManageChannel) || *owner == me)
        }
        _ => false,
    };
    if can_remove_from_group || (member.is_some() && (can_timeout || can_kick || can_ban)) {
        out.push(Entry::Divider);
        if can_remove_from_group && let Some(c) = &channel {
            let (st, g, u) = (state.clone(), c.id().to_owned(), uid.clone());
            out.push(
                Item::new("remove-member", t("Remove member").into_owned())
                    .icon("person_remove")
                    .destructive()
                    .on(move |w, cx| {
                        hooks::open(
                            Dialog::RemoveMember {
                                group: g.clone(),
                                user: u.clone(),
                            },
                            w,
                            cx,
                            &st,
                        )
                    })
                    .into(),
            );
        }
        if let (Some(sv), Some(m)) = (&server, &member) {
            if can_timeout && !in_timeout(m) {
                let (st, sv, u) = (state.clone(), sv.clone(), uid.clone());
                out.push(
                    Item::new("timeout", t("Timeout member").into_owned())
                        .icon("schedule")
                        .destructive()
                        .on(move |w, cx| {
                            hooks::open(
                                Dialog::TimeoutMember {
                                    server: sv.clone(),
                                    user: u.clone(),
                                },
                                w,
                                cx,
                                &st,
                            )
                        })
                        .into(),
                );
            }
            if can_timeout && in_timeout(m) {
                let (st, sv, u) = (state.clone(), sv.clone(), uid.clone());
                out.push(
                    Item::new("remove-timeout", t("Remove timeout").into_owned())
                        .icon("timer_off")
                        .destructive()
                        .on(move |w, cx| {
                            hooks::open(
                                Dialog::RemoveTimeout {
                                    server: sv.clone(),
                                    user: u.clone(),
                                },
                                w,
                                cx,
                                &st,
                            )
                        })
                        .into(),
                );
            }
            if can_kick {
                let (st, sv, u) = (state.clone(), sv.clone(), uid.clone());
                out.push(
                    Item::new("kick", t("Kick member").into_owned())
                        .icon("person_remove")
                        .destructive()
                        .on(move |w, cx| {
                            hooks::open(
                                Dialog::KickMember {
                                    server: sv.clone(),
                                    user: u.clone(),
                                },
                                w,
                                cx,
                                &st,
                            )
                        })
                        .into(),
                );
            }
            if can_ban {
                let (st, sv, u) = (state.clone(), sv.clone(), uid.clone());
                out.push(
                    Item::new("ban", t("Ban member").into_owned())
                        .icon("gavel")
                        .destructive()
                        .on(move |w, cx| {
                            hooks::open(
                                Dialog::BanMember {
                                    server: sv.clone(),
                                    user: u.clone(),
                                },
                                w,
                                cx,
                                &st,
                            )
                        })
                        .into(),
                );
            }
        }
    }
    // a person who is not a member of the server open now
    if member.is_none()
        && !is_self
        && let Some(sv) = s.current_server().map(str::to_owned)
        && perm::server(s, &sv, P::BanMembers)
        && s.store.member(&sv, &uid).is_none()
    {
        out.push(Entry::Divider);
        let (st, u) = (state.clone(), uid.clone());
        out.push(
            Item::new("ban-user", t("Ban user").into_owned())
                .icon("gavel")
                .destructive()
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::BanNonMember {
                            server: sv.clone(),
                            user: u.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
    }

    // Safety: remove friend, ignore, block, report
    if !is_self {
        out.push(Entry::Divider);
        if rel == R::Friend {
            let (st, u) = (state.clone(), uid.clone());
            out.push(
                Item::new("remove-friend", t("Remove friend").into_owned())
                    .icon("person_remove")
                    .destructive()
                    .on(move |_, cx| st.update(cx, |s, cx| s.relation(Relation::Remove, &u, cx)))
                    .into(),
            );
        }
        let ignored = prefs::is_ignored(cx, &uid);
        let (st, u) = (state.clone(), uid.clone());
        out.push(
            Item::new(
                "ignore",
                if ignored {
                    t("Stop ignoring")
                } else {
                    t("Ignore")
                }
                .into_owned(),
            )
            .icon(if ignored {
                "visibility"
            } else {
                "visibility_off"
            })
            .on(move |_, cx| prefs::toggle_ignore(&st, &u, cx))
            .into(),
        );
        if rel != R::Blocked {
            let (st, u) = (state.clone(), uid.clone());
            out.push(
                Item::new("block", t("Block user").into_owned())
                    .icon("block")
                    .destructive()
                    .on(move |_, cx| st.update(cx, |s, cx| s.relation(Relation::Block, &u, cx)))
                    .into(),
            );
        } else {
            let (st, u) = (state.clone(), uid.clone());
            out.push(
                Item::new("unblock", t("Unblock user").into_owned())
                    .icon("add_circle_outline")
                    .on(move |_, cx| st.update(cx, |s, cx| s.relation(Relation::Unblock, &u, cx)))
                    .into(),
            );
        }
        let effect = user
            .style
            .as_ref()
            .and_then(|st| st.effect.clone())
            .and_then(|e| e.strip_prefix("c:").map(str::to_owned));
        if let Some(effect) = effect {
            let st = state.clone();
            out.push(
                Item::new("report-effect", t("Report this effect").into_owned())
                    .icon("report")
                    .destructive()
                    .on(move |w, cx| {
                        hooks::open(
                            Dialog::ReportContent {
                                kind: "CommunityItem",
                                id: effect.clone(),
                                message: None,
                                label: Some(t("Community effect").into_owned()),
                            },
                            w,
                            cx,
                            &st,
                        )
                    })
                    .into(),
            );
        }
        if !user.privileged {
            let (st, u, m, name) = (
                state.clone(),
                uid.clone(),
                target.context_message.clone(),
                user.username.clone(),
            );
            out.push(
                Item::new("report-user", t("Report user").into_owned())
                    .icon("report")
                    .destructive()
                    .on(move |w, cx| {
                        hooks::open(
                            Dialog::ReportContent {
                                kind: "User",
                                id: u.clone(),
                                message: m.clone(),
                                label: Some(name.clone()),
                            },
                            w,
                            cx,
                            &st,
                        )
                    })
                    .into(),
            );
        }
    }

    // Developer tools
    if target.from_profile || prefs::copy_id() {
        out.push(Entry::Divider);
        let u = uid.clone();
        out.push(
            Item::new("copy-id", t("Copy user ID").into_owned())
                .icon("badge")
                .on(move |_, cx| copy(cx, u.clone()))
                .into(),
        );
    }
    out
}
