//! Permissions over the store, by the server's own `revolt-permissions`.

use serde_json::{Value, json};
use zrzur_core::Store;
use zrzur_core::permissions::{
    DEFAULT_PERMISSION_DIRECT_MESSAGE, DEFAULT_PERMISSION_VIEW_ONLY, Perms, can,
    channel_permissions, has, has_user, server_permissions, user_permissions,
};
use zrzur_types::permissions::{ChannelPermission as P, UserPermission as U};
use zrzur_types::{EventV1, parse_frame};

const GRANT_ALL_SAFE: u64 = P::GrantAllSafe as u64;
const VIEW: u64 = P::ViewChannel as u64;
const READ: u64 = P::ReadMessageHistory as u64;
const SEND: u64 = P::SendMessage as u64;
const CONNECT: u64 = P::Connect as u64;
const SPEAK: u64 = P::Speak as u64;
const ADMIN: u64 = P::Administrator as u64;
const KICK: u64 = P::KickMembers as u64;
const MOVE: u64 = P::MoveMembers as u64;

fn ev(v: Value) -> EventV1 {
    parse_frame(&v.to_string()).expect("event").0
}

fn user(id: &str, relationship: &str) -> Value {
    json!({"_id": id, "username": id.to_lowercase(), "discriminator": "0001", "relationship": relationship, "online": true})
}

fn member(user: &str, roles: &[&str]) -> Value {
    json!({"_id": {"server": "S", "user": user}, "joined_at": "2026-01-01T00:00:00Z", "roles": roles})
}

fn text(id: &str, extra: Value) -> Value {
    let mut c = json!({"channel_type": "TextChannel", "_id": id, "server": "S", "name": id});
    for (k, v) in extra.as_object().unwrap() {
        c[k] = v.clone();
    }
    c
}

/// A server owned by OWNER; ME is a member with `roles`.
/// Roles: MOD (rank 0, top), HELPER (rank 1), MUTED (rank 2, lowest).
fn store(me: Value, my_roles: &[&str], channels: Vec<Value>, extra_users: Vec<Value>) -> Store {
    let default = VIEW | READ | SEND | CONNECT | SPEAK;
    let mut users = vec![me.clone()];
    if me["_id"] != "OWNER" {
        users.push(user("OWNER", "None"));
    }
    users.extend(extra_users);
    let mut s = Store::new();
    s.apply(ev(json!({
        "type": "Ready",
        "users": users,
        "servers": [{
            "_id": "S", "owner": "OWNER", "name": "Zrzur", "approximate_member_count": 2, "channels": ["C", "LOCKED", "SYNC", "T", "ROOM"],
            "categories": [{"id": "CAT", "title": "Talk", "channels": ["SYNC"],
                            "default_permissions": {"a": 0, "d": SEND},
                            "role_permissions": {"HELPER": {"a": SEND, "d": 0}}}],
            "default_permissions": default,
            "roles": {
                "MOD": {"_id": "MOD", "name": "Mod", "permissions": {"a": KICK | MOVE, "d": 0}, "rank": 0},
                "HELPER": {"_id": "HELPER", "name": "Helper", "permissions": {"a": SEND, "d": 0}, "rank": 1},
                "MUTED": {"_id": "MUTED", "name": "Muted", "permissions": {"a": 0, "d": SEND | SPEAK}, "rank": 2},
                "ADMIN": {"_id": "ADMIN", "name": "Admin", "permissions": {"a": ADMIN, "d": 0}, "rank": 3}
            }
        }],
        "channels": channels,
        "members": [member("OWNER", &[]), member(me["_id"].as_str().unwrap(), my_roles)],
        "emojis": []
    })));
    s
}

fn server_channels() -> Vec<Value> {
    vec![
        text("C", json!({})),
        // @everyone cannot see LOCKED; HELPER can; MUTED is denied again
        text(
            "LOCKED",
            json!({
                "default_permissions": {"a": 0, "d": VIEW},
                "role_permissions": {"HELPER": {"a": VIEW, "d": 0}, "MUTED": {"a": 0, "d": VIEW}}
            }),
        ),
        // follows its category (CAT denies Send, gives it back to HELPER);
        // its own overrides are ignored while synced
        text(
            "SYNC",
            json!({"permissions_synced": true, "default_permissions": {"a": 0, "d": VIEW}}),
        ),
        // a thread under LOCKED uses LOCKED's overrides
        text("T", json!({"parent": "LOCKED"})),
        // a locked temporary voice room
        text(
            "ROOM",
            json!({"voice": {"temporary": "OWNER", "locked": true}}),
        ),
    ]
}

fn me() -> Value {
    user("ME", "User")
}

#[test]
fn the_owner_gets_everything() {
    let s = with_me(
        store(user("OWNER", "User"), &[], server_channels(), vec![]),
        "OWNER",
    );
    assert_eq!(server_permissions(&s, "S"), GRANT_ALL_SAFE);
    assert_eq!(channel_permissions(&s, "LOCKED"), GRANT_ALL_SAFE);
}

fn with_me(mut s: Store, id: &str) -> Store {
    s.me = Some(id.to_owned());
    s
}

#[test]
fn everyone_gets_the_server_default() {
    let s = with_me(store(me(), &[], server_channels(), vec![]), "ME");
    let perms = server_permissions(&s, "S");
    assert_eq!(perms, VIEW | READ | SEND | CONNECT | SPEAK);
    assert!(can(&s, "C", P::SendMessage));
    assert!(!can(&s, "C", P::KickMembers));
    // nothing seen: nothing at all
    assert_eq!(channel_permissions(&s, "LOCKED"), 0);
    // not a member of an unknown server
    assert_eq!(server_permissions(&s, "NOPE"), 0);
}

#[test]
fn roles_apply_lowest_first_so_the_higher_wins() {
    // HELPER (rank 1) allows Send, MUTED (rank 2, lower) denies it: HELPER wins
    let s = with_me(
        store(me(), &["MUTED", "HELPER"], server_channels(), vec![]),
        "ME",
    );
    let perms = server_permissions(&s, "S");
    assert!(has(perms, P::SendMessage));
    assert!(!has(perms, P::Speak), "MUTED's Speak deny stands");

    // MUTED alone: no Send
    let s = with_me(store(me(), &["MUTED"], server_channels(), vec![]), "ME");
    assert!(!has(server_permissions(&s, "S"), P::SendMessage));
}

#[test]
fn channel_overrides_and_their_order() {
    // HELPER opens LOCKED
    let s = with_me(store(me(), &["HELPER"], server_channels(), vec![]), "ME");
    assert!(can(&s, "LOCKED", P::ViewChannel));
    // the thread follows its parent
    assert!(can(&s, "T", P::ViewChannel));

    // HELPER (higher) opens it, MUTED (lower) closes it: HELPER's channel override applies last
    let s = with_me(
        store(me(), &["HELPER", "MUTED"], server_channels(), vec![]),
        "ME",
    );
    assert!(can(&s, "LOCKED", P::ViewChannel));

    // MUTED alone: still closed
    let s = with_me(store(me(), &["MUTED"], server_channels(), vec![]), "ME");
    assert_eq!(channel_permissions(&s, "LOCKED"), 0);
    assert_eq!(channel_permissions(&s, "T"), 0);
}

#[test]
fn a_member_override_wins_over_every_role() {
    let mut chans = server_channels();
    chans[1]["member_permissions"] = json!({"ME": {"a": VIEW, "d": 0}});
    let s = with_me(store(me(), &["MUTED"], chans, vec![]), "ME");
    assert!(can(&s, "LOCKED", P::ViewChannel));
}

#[test]
fn a_synced_channel_uses_its_category() {
    let s = with_me(store(me(), &[], server_channels(), vec![]), "ME");
    let perms = channel_permissions(&s, "SYNC");
    assert!(
        has(perms, P::ViewChannel),
        "the channel's own View deny is ignored while synced"
    );
    assert!(!has(perms, P::SendMessage), "the category denies Send");
    let s = with_me(store(me(), &["HELPER"], server_channels(), vec![]), "ME");
    assert!(can(&s, "SYNC", P::SendMessage));
}

#[test]
fn a_closed_room_keeps_out_all_but_moderators() {
    let s = with_me(store(me(), &[], server_channels(), vec![]), "ME");
    let perms = channel_permissions(&s, "ROOM");
    assert!(has(perms, P::ViewChannel));
    assert!(!has(perms, P::Connect));
    let s = with_me(store(me(), &["MOD"], server_channels(), vec![]), "ME");
    assert!(can(&s, "ROOM", P::Connect));
}

#[test]
fn a_timeout_leaves_only_viewing() {
    let mut s = with_me(store(me(), &["HELPER"], server_channels(), vec![]), "ME");
    s.apply(ev(json!({
        "type": "ServerMemberUpdate",
        "id": {"server": "S", "user": "ME"},
        "data": {"timeout": "2099-01-01T00:00:00Z"},
        "clear": []
    })));
    assert!(
        s.member("S", "ME").unwrap().timeout.is_some(),
        "timeout stored"
    );
    assert_eq!(server_permissions(&s, "S"), VIEW | READ);
    assert_eq!(channel_permissions(&s, "C"), VIEW | READ);
    // measured against the time given: after it ended, all back
    let later = std::time::UNIX_EPOCH + std::time::Duration::from_secs(4_200_000_000);
    assert!(Perms::new(&s).at(later).can("C", P::SendMessage));
}

#[test]
fn an_administrator_has_everything_even_in_timeout() {
    let mut s = with_me(store(me(), &["ADMIN"], server_channels(), vec![]), "ME");
    assert_eq!(server_permissions(&s, "S"), GRANT_ALL_SAFE);
    assert_eq!(channel_permissions(&s, "LOCKED"), GRANT_ALL_SAFE);
    s.apply(ev(json!({
        "type": "ServerMemberUpdate",
        "id": {"server": "S", "user": "ME"},
        "data": {"timeout": "2099-01-01T00:00:00Z"},
        "clear": []
    })));
    assert_eq!(server_permissions(&s, "S"), GRANT_ALL_SAFE);
    assert!(can(&s, "LOCKED", P::SendMessage));
}

#[test]
fn a_server_mute_takes_the_microphone() {
    let mut s = with_me(store(me(), &[], server_channels(), vec![]), "ME");
    s.apply(ev(json!({
        "type": "ServerMemberUpdate",
        "id": {"server": "S", "user": "ME"},
        "data": {"can_publish": false},
        "clear": []
    })));
    assert!(!can(&s, "C", P::Speak));
    assert!(can(&s, "C", P::Connect));
}

#[test]
fn view_as_roles() {
    // the owner views the server as @everyone, then as HELPER
    let s = with_me(
        store(user("OWNER", "User"), &[], server_channels(), vec![]),
        "OWNER",
    );
    let everyone = Perms::new(&s).view_as("S", vec![]);
    assert_eq!(everyone.channel("LOCKED"), 0);
    assert_eq!(everyone.server("S"), VIEW | READ | SEND | CONNECT | SPEAK);
    let helper = Perms::new(&s).view_as("S", vec!["HELPER".into()]);
    assert!(helper.can("LOCKED", P::ViewChannel));
    // another server's view changes nothing here
    assert_eq!(
        Perms::new(&s).view_as("OTHER", vec![]).server("S"),
        GRANT_ALL_SAFE
    );
}

fn dm_store(bob_relationship: &str, bob_extra: Value) -> Store {
    let mut bob = user("BOB", bob_relationship);
    for (k, v) in bob_extra.as_object().unwrap() {
        bob[k] = v.clone();
    }
    let mut chans = server_channels();
    chans.extend([
        json!({"channel_type": "DirectMessage", "_id": "D", "active": true, "recipients": ["ME", "BOB"]}),
        json!({"channel_type": "SavedMessages", "_id": "SAVED", "user": "ME"}),
        json!({"channel_type": "SavedMessages", "_id": "THEIRS", "user": "BOB"}),
        json!({"channel_type": "Group", "_id": "G", "name": "g", "owner": "BOB", "recipients": ["ME", "BOB"],
               "permissions": SEND}),
        json!({"channel_type": "Group", "_id": "MINE", "name": "m", "owner": "ME", "recipients": ["ME", "BOB"]}),
    ]);
    with_me(store(me(), &[], chans, vec![bob]), "ME")
}

#[test]
fn direct_messages() {
    let s = dm_store("Friend", json!({}));
    assert_eq!(
        channel_permissions(&s, "D"),
        *DEFAULT_PERMISSION_DIRECT_MESSAGE
    );
    assert_eq!(user_permissions(&s, "BOB"), u64::MAX);

    // blocked either way: read only, and only Access towards them
    for rel in ["Blocked", "BlockedOther"] {
        let s = dm_store(rel, json!({}));
        assert_eq!(
            channel_permissions(&s, "D"),
            *DEFAULT_PERMISSION_VIEW_ONLY,
            "{rel}"
        );
        assert!(!can(&s, "D", P::SendMessage));
        assert_eq!(user_permissions(&s, "BOB"), U::Access as u64);
    }

    // an official account cannot be answered
    let s = dm_store("None", json!({"official": true}));
    assert_eq!(channel_permissions(&s, "D"), *DEFAULT_PERMISSION_VIEW_ONLY);

    // a stranger we share a group with: the server decides about privacy
    let s = dm_store("None", json!({}));
    assert!(can(&s, "D", P::SendMessage));
    let u = user_permissions(&s, "BOB");
    assert!(has_user(u, U::ViewProfile), "group in common");
    assert!(has_user(u, U::SendMessage));
    assert!(!has_user(u, U::Invite));
    assert_eq!(user_permissions(&s, "ME"), u64::MAX);
}

#[test]
fn saved_messages_and_groups() {
    let s = dm_store("None", json!({}));
    assert_eq!(channel_permissions(&s, "SAVED"), GRANT_ALL_SAFE);
    assert_eq!(channel_permissions(&s, "THEIRS"), 0);
    // a member of BOB's group: view only plus what the group allows
    assert_eq!(channel_permissions(&s, "G"), VIEW | READ | SEND);
    assert!(!can(&s, "G", P::ManageChannel));
    assert_eq!(channel_permissions(&s, "MINE"), GRANT_ALL_SAFE);
    assert_eq!(channel_permissions(&s, "MISSING"), 0);
}

#[test]
fn a_staff_account_keeps_out_of_private_conversations() {
    let mut s = dm_store("None", json!({}));
    s.users.get_mut("ME").unwrap().privileged = true;
    assert_eq!(server_permissions(&s, "S"), GRANT_ALL_SAFE);
    assert_eq!(channel_permissions(&s, "LOCKED"), GRANT_ALL_SAFE);
    assert_eq!(channel_permissions(&s, "THEIRS"), 0);
}
