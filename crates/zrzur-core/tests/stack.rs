//! End-to-end checks against a real local Zrzur server (the 26.5 stack).
//!
//! Skipped unless `ZRZUR_STACK` is set, e.g.
//! `ZRZUR_STACK=http://127.0.0.1:54702 ZRZUR_MAIL=http://127.0.0.1:54080 cargo test -p zrzur-core --test stack -- --nocapture`
//!
//! Creates two fresh accounts through the real sign-up (mail catcher for the
//! verification link), so no shared test accounts are used or written down.

use std::time::Duration;

use serde_json::json;
use zrzur_core::gateway::{self, GatewayEvent, ReadyFields};
use zrzur_core::models as v0;
use zrzur_core::{Api, Store};
use zrzur_types::EventV1;

fn stack() -> Option<(String, String)> {
    let api = std::env::var("ZRZUR_STACK").ok()?;
    let mail = std::env::var("ZRZUR_MAIL").unwrap_or_else(|_| "http://127.0.0.1:54080".into());
    Some((api, mail))
}

fn random(n: usize) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let mut x = nanos as u64 ^ 0x9E37_79B9_7F4A_7C15;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (b'a' + (x % 26) as u8) as char
        })
        .collect()
}

/// Finds the newest verification code sent to `email` in the mail catcher.
async fn verification_code(mail: &str, email: &str) -> String {
    let http = reqwest::Client::new();
    for _ in 0..40 {
        let list: serde_json::Value = http
            .get(format!("{mail}/email"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        for m in list.as_array().into_iter().flatten().rev() {
            let to = m["to"].to_string();
            if !to.contains(email) {
                continue;
            }
            let body = format!(
                "{} {}",
                m["text"].as_str().unwrap_or(""),
                m["html"].as_str().unwrap_or("")
            );
            if let Some(i) = body.find("/login/verify/") {
                let code: String = body[i + 14..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                    .collect();
                return code;
            }
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    panic!("no verification mail for {email}");
}

/// Signs up a new person, verifies the address, signs in and picks a username.
async fn new_account(base: &str, mail: &str) -> (Api, v0::User, String) {
    let api = Api::new(base);
    let email = format!("native-{}@zrzur.test", random(10));
    let password = format!("Native-{}-26!", random(12));
    let create: v0::DataCreateAccount = serde_json::from_value(
        json!({ "email": email, "password": password, "birth_month": "1995-04" }),
    )
    .unwrap();
    api.create_account(&create).await.expect("create account");
    let code = verification_code(mail, &email).await;
    api.verify_email(&code).await.expect("verify");

    let login: v0::DataLogin = serde_json::from_value(json!({
        "email": email, "password": password, "friendly_name": "zrzur-native tests"
    }))
    .unwrap();
    let session = match api.login(&login).await.expect("login") {
        v0::ResponseLogin::Success(s) => s,
        other => panic!("unexpected login answer: {other:?}"),
    };
    let api = api.with_token(Some(&session.token));
    let user = api
        .onboard_complete(&format!("native{}", random(8)))
        .await
        .expect("onboard");
    (api, user, password)
}

#[tokio::test]
async fn whole_flow_against_the_stack() {
    let Some((base, mail)) = stack() else {
        eprintln!("ZRZUR_STACK not set: skipped");
        return;
    };

    // Instance config
    let config = Api::new(&base).config().await.expect("config");
    eprintln!("server {} ws {}", config.version(), config.ws);
    assert!(!config.ws.is_empty());

    // Two people
    let (alice, alice_user, alice_password) = new_account(&base, &mail).await;
    let (bob, bob_user, _) = new_account(&base, &mail).await;
    assert_eq!(alice.me().await.unwrap().id, alice_user.id);

    // Wrong password is a typed error
    let bad: v0::DataLogin = serde_json::from_value(
        json!({ "email": "nobody@zrzur.test", "password": "wrong-password-1" }),
    )
    .unwrap();
    let err = Api::new(&base).login(&bad).await.unwrap_err();
    eprintln!("bad login: {err}");
    assert_eq!(err.kind().as_deref(), Some("InvalidCredentials"));

    // Events socket for Alice; Ready must parse with the server's own types
    let (socket, mut events) =
        gateway::spawn(&config.ws, alice.token().unwrap(), ReadyFields::app());
    let mut store = Store::new();
    let ready = tokio::time::timeout(Duration::from_secs(15), async {
        while let Some(e) = events.recv().await {
            if let GatewayEvent::Event(e) = e {
                let is_ready = matches!(*e, EventV1::Ready { .. });
                store.apply(*e);
                if is_ready {
                    return true;
                }
            }
        }
        false
    })
    .await
    .expect("ready in time");
    assert!(ready && store.ready);
    assert_eq!(store.me.as_deref(), Some(alice_user.id.as_str()));

    // Server with a channel
    let create: v0::DataCreateServer =
        serde_json::from_value(json!({ "name": "Native test" })).unwrap();
    let created = alice.create_server(&create).await.expect("create server");
    let channel = created
        .channels
        .first()
        .expect("default channel")
        .id()
        .to_owned();

    // Bob joins through an invite
    let invite = alice.create_invite(&channel).await.expect("invite");
    let code = serde_json::to_value(&invite).unwrap()["_id"]
        .as_str()
        .unwrap()
        .to_owned();
    bob.join_invite(&code).await.expect("join");

    // Bob sends; Alice's socket delivers it into her store
    let send: v0::DataMessageSend = serde_json::from_value(
        json!({ "content": "مرحبا from **native** <@".to_owned() + &alice_user.id + ">" }),
    )
    .unwrap();
    let sent = bob
        .send_message(&channel, &send, Some(&random(16)))
        .await
        .expect("send");
    let got = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(e) = events.recv().await {
            if let GatewayEvent::Event(e) = e {
                let changes = store.apply(*e);
                if changes.messages.contains(&channel)
                    || store
                        .messages
                        .get(&channel)
                        .is_some_and(|l| l.by_id.contains_key(&sent.id))
                {
                    return true;
                }
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    // The live message may be skipped when the channel was never opened;
    // fetching the page must have it either way.
    let page = alice
        .messages(
            &channel,
            &serde_json::from_value(json!({ "limit": 50, "include_users": true })).unwrap(),
        )
        .await
        .expect("history");
    let (messages, users) = match page {
        v0::BulkMessageResponse::MessagesAndUsers {
            messages, users, ..
        } => (messages, users),
        v0::BulkMessageResponse::JustMessages(m) => (m, vec![]),
    };
    assert!(messages.iter().any(|m| m.id == sent.id));
    assert!(users.iter().any(|u| u.id == bob_user.id));
    eprintln!(
        "live event seen: {got}; history has {} messages",
        messages.len()
    );
    assert!(
        store.mention_count(&channel) >= 1 || !got,
        "mention counted"
    );

    // React, edit, delete
    alice.react(&channel, &sent.id, "👍").await.expect("react");
    let edit: v0::DataEditMessage = serde_json::from_value(json!({ "content": "edited" })).unwrap();
    bob.edit_message(&channel, &sent.id, &edit)
        .await
        .expect("edit");
    alice.ack(&channel, &sent.id).await.expect("ack");
    bob.delete_message(&channel, &sent.id)
        .await
        .expect("delete");

    // Friends
    let bob_name = format!("{}#{}", bob_user.username, bob_user.discriminator);
    alice
        .send_friend_request(&bob_name)
        .await
        .expect("friend request");
    bob.accept_friend(&alice_user.id).await.expect("accept");
    let dm = alice.open_dm(&bob_user.id).await.expect("dm");
    eprintln!("dm {}", dm.id());

    // Give the socket a moment, then check what it carried
    tokio::time::sleep(Duration::from_millis(800)).await;
    while let Ok(e) = events.try_recv() {
        if let GatewayEvent::Event(e) = e {
            store.apply(*e);
        }
    }
    eprintln!("unhandled event types: {:?}", store.unhandled);
    assert!(
        store.friends().iter().any(|u| u.id == bob_user.id),
        "friendship arrived live"
    );

    socket.stop();
    let mfa: v0::MFAResponse =
        serde_json::from_value(json!({ "password": alice_password })).unwrap();
    let ticket = alice.mfa_ticket(&mfa).await.expect("mfa ticket");
    alice
        .delete_server(&created.server.id, &ticket.token)
        .await
        .expect("delete server");
    alice.logout().await.expect("logout");
    bob.logout().await.expect("logout");
}

/// A valid 2x2 RGBA PNG built by hand (stored deflate, real CRCs), so the
/// file server's image check passes without an image crate.
fn tiny_png() -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    let (w, h) = (2u32, 2u32);
    // each row: filter byte 0 (none), then w RGBA pixels
    let row = [&[0u8][..], &[0x2E, 0x8B, 0x57, 0xFF].repeat(w as usize)].concat();
    let raw = row.repeat(h as usize);
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 0x01, 0x01];
    z.extend_from_slice(&(raw.len() as u16).to_le_bytes());
    z.extend_from_slice(&(!(raw.len() as u16)).to_le_bytes());
    z.extend_from_slice(&raw);
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &z);
    chunk(&mut png, b"IEND", &[]);
    png
}

#[tokio::test]
async fn settings_routes() {
    use zrzur_core::routes::Override;
    use zrzur_types::permissions::ChannelPermission;

    let Some((base, mail)) = stack() else {
        eprintln!("ZRZUR_STACK not set: skipped");
        return;
    };
    let config = Api::new(&base).config().await.expect("config");
    let files = config.files_url().expect("file server url");
    let (alice, _alice_user, alice_password) = new_account(&base, &mail).await;
    let (bob, bob_user, _) = new_account(&base, &mail).await;

    // Avatar: upload to the file server, then set it on the profile
    let file_id = alice
        .upload(&files, "avatars", "avatar.png", &tiny_png(), "image/png")
        .await
        .expect("upload avatar");
    eprintln!("uploaded avatar {file_id}");
    let edit: v0::DataEditUser = serde_json::from_value(json!({ "avatar": file_id })).unwrap();
    let me = alice.edit_me(&edit).await.expect("edit_me avatar");
    assert_eq!(
        me.avatar.as_ref().map(|f| f.id.as_str()),
        Some(file_id.as_str())
    );

    // Username (needs the password)
    let new_name = format!("nat{}", random(8));
    let renamed = alice
        .change_username(&new_name, &alice_password)
        .await
        .expect("change username");
    assert_eq!(renamed.username, new_name);

    // Server, role: create, edit, permissions, ranks, delete
    let create: v0::DataCreateServer =
        serde_json::from_value(json!({ "name": "Native settings" })).unwrap();
    let created = alice.create_server(&create).await.expect("create server");
    let server = created.server.id.clone();
    let channel = created
        .channels
        .first()
        .expect("default channel")
        .id()
        .to_owned();

    let role: v0::DataCreateRole = serde_json::from_value(json!({ "name": "Helpers" })).unwrap();
    let role = alice
        .create_role(&server, &role)
        .await
        .expect("create role");
    let edit: v0::DataEditRole =
        serde_json::from_value(json!({ "name": "Helpers+", "colour": "#2e8b57", "hoist": true }))
            .unwrap();
    let edited = alice
        .edit_role(&server, &role.id, &edit)
        .await
        .expect("edit role");
    assert_eq!(edited.name, "Helpers+");
    let send = ChannelPermission::SendMessage as u64;
    let s = alice
        .set_role_permissions(
            &server,
            &role.id,
            Override {
                allow: send,
                deny: 0,
            },
        )
        .await
        .expect("role permissions");
    assert_eq!(
        s.roles.get(&role.id).map(|r| r.permissions.a),
        Some(send as i64)
    );
    let s = alice
        .set_default_permissions(&server, created.server.default_permissions as u64)
        .await
        .expect("default permissions");
    assert_eq!(s.default_permissions, created.server.default_permissions);
    alice
        .edit_role_ranks(&server, std::slice::from_ref(&role.id))
        .await
        .expect("role ranks");
    assert_eq!(
        alice
            .role(&server, &role.id)
            .await
            .expect("fetch role")
            .name,
        "Helpers+"
    );

    // Channel overrides
    alice
        .set_channel_role_permissions(
            &channel,
            &role.id,
            Override {
                allow: send,
                deny: 0,
            },
        )
        .await
        .expect("channel role permissions");
    let default = v0::DataDefaultChannelPermissions::Field {
        permissions: Override { allow: 0, deny: 0 },
    };
    alice
        .set_channel_default_permissions(&channel, &default)
        .await
        .expect("channel default permissions");
    alice
        .delete_role(&server, &role.id)
        .await
        .expect("delete role");

    // Members: Bob joins, is found by name, banned, listed, unbanned
    let invite = alice.create_invite(&channel).await.expect("invite");
    let code = serde_json::to_value(&invite).unwrap()["_id"]
        .as_str()
        .unwrap()
        .to_owned();
    bob.join_invite(&code).await.expect("join");
    let found = alice
        .query_members(&server, &bob_user.username[..6])
        .await
        .expect("query members");
    assert!(
        found.users.iter().any(|u| u.id == bob_user.id),
        "query finds bob"
    );
    let ban: v0::DataBanCreate =
        serde_json::from_value(json!({ "reason": "settings test" })).unwrap();
    alice.ban(&server, &bob_user.id, &ban).await.expect("ban");
    let bans = alice.bans(&server).await.expect("bans");
    assert!(bans.users.iter().any(|u| u.id == bob_user.id));
    alice.unban(&server, &bob_user.id).await.expect("unban");
    assert!(alice.bans(&server).await.expect("bans").users.is_empty());

    // Messages: pin list, clear reactions
    let send: v0::DataMessageSend = serde_json::from_value(json!({ "content": "pin me" })).unwrap();
    let msg = alice
        .send_message(&channel, &send, None)
        .await
        .expect("send");
    alice.pin(&channel, &msg.id).await.expect("pin");
    let pinned = match alice
        .pinned_messages(&channel, false)
        .await
        .expect("pinned")
    {
        v0::BulkMessageResponse::JustMessages(m) => m,
        v0::BulkMessageResponse::MessagesAndUsers { messages, .. } => messages,
    };
    assert!(
        pinned.iter().any(|m| m.id == msg.id),
        "pinned list has the message"
    );
    alice.react(&channel, &msg.id, "👍").await.expect("react");
    alice
        .clear_reactions(&channel, &msg.id)
        .await
        .expect("clear reactions");

    // Webhooks: off on some instances; then the server says so
    match alice.channel_webhooks(&channel).await {
        Ok(list) => eprintln!("webhooks: {}", list.len()),
        Err(e) => eprintln!("webhooks unavailable here: {e}"),
    }

    // Account security: sessions, MFA status and methods, recovery codes
    let sessions = alice.sessions().await.expect("sessions");
    assert!(!sessions.is_empty());
    let status = alice.mfa_status().await.expect("mfa status");
    assert!(!status.totp_mfa);
    let methods = alice.mfa_methods().await.expect("mfa methods");
    eprintln!("mfa methods {methods:?}, {} sessions", sessions.len());
    let mfa: v0::MFAResponse =
        serde_json::from_value(json!({ "password": alice_password })).unwrap();
    let ticket = alice.mfa_ticket(&mfa).await.expect("mfa ticket");
    let codes = alice
        .generate_recovery_codes(&ticket.token)
        .await
        .expect("recovery codes");
    assert!(!codes.is_empty());
    let ticket = alice.mfa_ticket(&mfa).await.expect("mfa ticket");
    let secret = alice
        .totp_generate_secret(&ticket.token)
        .await
        .expect("totp secret");
    assert!(!secret.secret.is_empty());

    // Clean up: delete the server, sign both out
    let ticket = alice.mfa_ticket(&mfa).await.expect("mfa ticket");
    alice
        .delete_server(&server, &ticket.token)
        .await
        .expect("delete server");
    alice.logout().await.expect("logout");
    bob.logout().await.expect("logout");
}
