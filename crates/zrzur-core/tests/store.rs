//! Store behaviour per event, with the server's own JSON shapes.

use serde_json::json;
use zrzur_core::Store;
use zrzur_types::{EventV1, parse_frame};

fn ev(v: serde_json::Value) -> EventV1 {
    parse_frame(&v.to_string()).expect("event").0
}

fn ready() -> Store {
    let mut s = Store::new();
    s.apply(ev(json!({
        "type": "Ready",
        "users": [
            {"_id": "ME", "username": "maher", "discriminator": "0001", "relationship": "User", "online": true},
            {"_id": "BOB", "username": "bob", "discriminator": "0002", "relationship": "Friend", "online": true}
        ],
        "servers": [{
            "_id": "S", "owner": "ME", "name": "Zrzur", "channels": ["C1", "C2", "C3"],
            "categories": [{"id": "CAT", "title": "Talk", "channels": ["C2", "C3"]}],
            "default_permissions": 0, "approximate_member_count": 2
        }],
        "channels": [
            {"channel_type": "TextChannel", "_id": "C1", "server": "S", "name": "rules", "last_message_id": "01B"},
            {"channel_type": "TextChannel", "_id": "C2", "server": "S", "name": "general"},
            {"channel_type": "TextChannel", "_id": "C3", "server": "S", "name": "media"},
            {"channel_type": "DirectMessage", "_id": "D", "active": true, "recipients": ["ME", "BOB"], "last_message_id": "01C"}
        ],
        "members": [{"_id": {"server": "S", "user": "ME"}, "joined_at": "2026-01-01T00:00:00Z", "roles": ["R"]}],
        "emojis": [],
        "channel_unreads": [{"_id": {"channel": "C1", "user": "ME"}, "last_id": "01A", "mentions": []}]
    })));
    s
}

fn message(id: &str, channel: &str, author: &str, content: &str) -> serde_json::Value {
    json!({"type": "Message", "_id": id, "channel": channel, "author": author, "content": content})
}

#[test]
fn ready_fills_everything() {
    let s = ready();
    assert!(s.ready);
    assert_eq!(s.me.as_deref(), Some("ME"));
    assert_eq!(s.friends().len(), 1);
    assert!(s.is_unread("C1"));
    assert!(!s.is_unread("C2"));
    let layout = s.server_layout(&s.servers["S"]);
    assert_eq!(layout[0].1, vec!["C1".to_string()]);
    assert_eq!(layout[1].0.as_ref().unwrap().1, "Talk");
    assert_eq!(s.conversations().len(), 1);
    assert_eq!(s.dm_partner(&s.channels["D"]).unwrap().username, "bob");
}

#[test]
fn messages_mentions_and_acks() {
    let mut s = ready();
    s.apply(ev(message("01D", "C2", "BOB", "hi <@ME>")
        .as_object()
        .map(|o| {
            let mut o = o.clone();
            o.insert("mentions".into(), json!(["ME"]));
            serde_json::Value::Object(o)
        })
        .unwrap()));
    assert_eq!(s.messages["C2"].len(), 1);
    assert_eq!(s.mention_count("C2"), 1);
    assert!(s.is_unread("C2"));
    s.apply(ev(
        json!({"type": "ChannelAck", "id": "C2", "user": "ME", "message_id": "01D"}),
    ));
    assert_eq!(s.mention_count("C2"), 0);
    assert!(!s.is_unread("C2"));
}

#[test]
fn edits_reactions_and_deletes() {
    let mut s = ready();
    s.apply(ev(message("01D", "C2", "BOB", "first")));
    s.apply(ev(json!({"type": "MessageUpdate", "id": "01D", "channel": "C2", "data": {"content": "edited"}, "clear": []})));
    assert_eq!(
        s.messages["C2"].by_id["01D"].content.as_deref(),
        Some("edited")
    );
    s.apply(ev(json!({"type": "MessageReact", "id": "01D", "channel_id": "C2", "user_id": "ME", "emoji_id": "👍"})));
    assert_eq!(s.messages["C2"].by_id["01D"].reactions["👍"].len(), 1);
    s.apply(ev(json!({"type": "MessageUnreact", "id": "01D", "channel_id": "C2", "user_id": "ME", "emoji_id": "👍"})));
    assert!(s.messages["C2"].by_id["01D"].reactions.is_empty());
    s.apply(ev(
        json!({"type": "MessageDelete", "id": "01D", "channel": "C2"}),
    ));
    assert!(s.messages["C2"].is_empty());
}

#[test]
fn a_deleted_message_takes_its_mention_with_it() {
    let mut s = ready();
    for id in ["01D", "01E", "01F"] {
        let mut m = message(id, "C2", "BOB", "hi <@ME>");
        m["mentions"] = json!(["ME"]);
        s.apply(ev(m));
    }
    assert_eq!(s.mention_count("C2"), 3);
    s.apply(ev(
        json!({"type": "MessageDelete", "id": "01D", "channel": "C2"}),
    ));
    assert_eq!(s.mention_count("C2"), 2);
    s.apply(ev(
        json!({"type": "BulkMessageDelete", "ids": ["01E", "01F"], "channel": "C2"}),
    ));
    assert_eq!(s.mention_count("C2"), 0);
}

#[test]
fn typing_ignores_me_and_stops_on_message() {
    let mut s = ready();
    s.apply(ev(
        json!({"type": "ChannelStartTyping", "id": "C2", "user": "BOB"}),
    ));
    s.apply(ev(
        json!({"type": "ChannelStartTyping", "id": "C2", "user": "ME"}),
    ));
    assert_eq!(s.typing_in("C2"), vec!["BOB"]);
    s.apply(ev(message("01E", "C2", "BOB", "done")));
    assert!(s.typing_in("C2").is_empty());
}

#[test]
fn user_and_server_updates_clear_fields() {
    let mut s = ready();
    s.apply(ev(
        json!({"type": "UserUpdate", "id": "BOB", "data": {"display_name": "Bobby"}, "clear": []}),
    ));
    assert_eq!(s.display_name("BOB", None), "Bobby");
    s.apply(ev(
        json!({"type": "UserUpdate", "id": "BOB", "data": {}, "clear": ["DisplayName"]}),
    ));
    assert_eq!(s.display_name("BOB", None), "bob");
    s.apply(ev(json!({"type": "ServerUpdate", "id": "S", "data": {"name": "Zrzur!"}, "clear": ["Categories"]})));
    assert_eq!(s.servers["S"].name, "Zrzur!");
    assert_eq!(s.server_layout(&s.servers["S"]).len(), 1);
}

#[test]
fn channels_come_and_go_with_the_server() {
    let mut s = ready();
    s.apply(ev(json!({"type": "ChannelCreate", "channel_type": "TextChannel", "_id": "C4", "server": "S", "name": "new"})));
    assert!(s.servers["S"].channels.contains(&"C4".to_string()));
    s.apply(ev(json!({"type": "ChannelDelete", "id": "C4"})));
    assert!(!s.servers["S"].channels.contains(&"C4".to_string()));
    s.apply(ev(
        json!({"type": "ServerMemberLeave", "id": "S", "user": "ME", "reason": "Leave"}),
    ));
    assert!(s.servers.is_empty());
    assert!(!s.channels.contains_key("C1"));
}

#[test]
fn voice_join_move_leave() {
    let mut s = ready();
    let state = json!({"id": "BOB", "joined_at": "2026-01-01T00:00:00Z", "is_receiving": true, "is_publishing": true, "screensharing": false, "camera": false});
    s.apply(ev(
        json!({"type": "VoiceChannelJoin", "id": "C2", "state": state}),
    ));
    assert_eq!(s.voice["C2"].len(), 1);
    s.apply(ev(json!({"type": "VoiceChannelMove", "user": "BOB", "from": "C2", "to": "C3", "state": state})));
    assert!(s.voice["C2"].is_empty());
    assert_eq!(s.voice["C3"].len(), 1);
    s.apply(ev(
        json!({"type": "VoiceChannelLeave", "id": "C3", "user": "BOB"}),
    ));
    assert!(s.voice["C3"].is_empty());
}

#[test]
fn a_rooms_status_goes_with_its_last_person() {
    let mut s = ready();
    let state = |id: &str| json!({"id": id, "joined_at": "2026-01-01T00:00:00Z", "is_receiving": true, "is_publishing": true, "screensharing": false, "camera": false});
    for who in ["BOB", "ME"] {
        s.apply(ev(
            json!({"type": "VoiceChannelJoin", "id": "C2", "state": state(who)}),
        ));
    }
    s.apply(ev(
        json!({"type": "VoiceStatusUpdate", "id": "C2", "status": "Ranked", "user": "BOB"}),
    ));
    s.apply(ev(
        json!({"type": "VoiceChannelLeave", "id": "C2", "user": "BOB"}),
    ));
    assert_eq!(s.voice_status["C2"], "Ranked");
    s.apply(ev(json!({"type": "VoiceChannelMove", "user": "ME", "from": "C2", "to": "C3", "state": state("ME")})));
    assert!(s.voice_status.is_empty());
    // cleared by hand
    s.apply(ev(
        json!({"type": "VoiceStatusUpdate", "id": "C3", "status": "Film", "user": "ME"}),
    ));
    s.apply(ev(
        json!({"type": "VoiceStatusUpdate", "id": "C3", "user": "ME"}),
    ));
    assert!(s.voice_status.is_empty());
}

#[test]
fn a_new_role_from_its_update_event() {
    let mut s = ready();
    // what the server sends when a role is created: a partial with no `_id`
    s.apply(ev(json!({
        "type": "ServerRoleUpdate", "id": "S", "role_id": "NEW",
        "data": {"name": "مشرف", "permissions": {"a": 0, "d": 0}, "rank": 3}, "clear": []
    })));
    let role = &s.servers["S"].roles["NEW"];
    assert_eq!(role.name, "مشرف");
    assert_eq!(role.rank, 3);
}

/// (security M1) the words of an encrypted message never come from the server
#[test]
fn encrypted_messages_ignore_server_text() {
    let mut s = ready();
    let mut m = message("01E", "D", "BOB", "plain words from the server");
    m["e2ee"] = json!({"epoch": 1, "device": "DEV", "data": "AAAA"});
    s.apply(ev(m));
    assert_eq!(s.messages["D"].by_id["01E"].content, None);
    // the chat is now known to be encrypted: no plain send or call there
    assert!(zrzur_core::known_encrypted::has("D"));
    // this device decrypted it
    s.messages
        .get_mut("D")
        .unwrap()
        .by_id
        .get_mut("01E")
        .unwrap()
        .content = Some("decrypted".into());
    s.apply(ev(json!({"type": "MessageUpdate", "id": "01E", "channel": "D", "data": {"content": "server edit"}, "clear": []})));
    assert_eq!(
        s.messages["D"].by_id["01E"].content.as_deref(),
        Some("decrypted")
    );
}

/// A forum has no messages of its own: its posts carry them
#[test]
fn a_forum_is_unread_when_one_of_its_posts_is() {
    let mut s = ready();
    let post = |id: &str, owner: &str, last: Option<&str>, archived: bool| {
        let mut post = json!({
            "type": "ChannelCreate", "channel_type": "TextChannel", "_id": id, "server": "S1", "name": id, "parent": "F",
            "thread": { "owner": owner, "archived": archived, "locked": false, "tags": [] },
        });
        if let Some(last) = last {
            post["last_message_id"] = last.into();
        }
        ev(post)
    };
    s.apply(ev(json!({
        "type": "ChannelCreate", "channel_type": "TextChannel", "_id": "F", "server": "S1", "name": "help",
        "forum": { "tags": [], "require_tag": false },
    })));
    assert!(!s.is_unread("F"), "nothing in it");
    s.apply(post("P1", "ME", None, false));
    s.apply(post("P2", "BOB", Some("Q2"), true));
    assert!(
        !s.is_unread("F"),
        "one's own new post and an archived one say nothing"
    );
    s.apply(post("P3", "BOB", Some("Q3"), false));
    assert!(s.is_unread("F"));
    assert_eq!(s.unread_posts("F"), ["P3"]);
    assert_eq!(s.newest("F").as_deref(), Some("Q3"));

    // seen in the list: posts never opened are read with it
    s.mark_read("F", "Q3");
    assert!(!s.is_unread("F"));
    // an opened one goes by its own mark
    s.mark_read("P3", "Q1");
    assert!(s.is_unread("F"));
    s.mark_read("P3", "Q3");
    assert!(!s.is_unread("F"));

    let mut call = message("Q4", "P2", "BOB", "<@ME>");
    call["mentions"] = json!(["ME"]);
    s.apply(ev(call));
    assert_eq!(
        (s.is_unread("F"), s.mentions_in("F"), s.mention_count("F")),
        (true, 1, 0)
    );
    assert_eq!(s.mentions_in("C1"), s.mention_count("C1"));
}
