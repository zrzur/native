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
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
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
        let list: serde_json::Value = http.get(format!("{mail}/email")).send().await.unwrap().json().await.unwrap();
        for m in list.as_array().into_iter().flatten().rev() {
            let to = m["to"].to_string();
            if !to.contains(email) {
                continue;
            }
            let body = format!("{} {}", m["text"].as_str().unwrap_or(""), m["html"].as_str().unwrap_or(""));
            if let Some(i) = body.find("/login/verify/") {
                let code: String = body[i + 14..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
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
    let create: v0::DataCreateAccount = serde_json::from_value(json!({ "email": email, "password": password, "birth_month": "1995-04" })).unwrap();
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
    let user = api.onboard_complete(&format!("native{}", random(8))).await.expect("onboard");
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
    let bad: v0::DataLogin =
        serde_json::from_value(json!({ "email": "nobody@zrzur.test", "password": "wrong-password-1" })).unwrap();
    let err = Api::new(&base).login(&bad).await.unwrap_err();
    eprintln!("bad login: {err}");
    assert_eq!(err.kind().as_deref(), Some("InvalidCredentials"));

    // Events socket for Alice; Ready must parse with the server's own types
    let (socket, mut events) = gateway::spawn(&config.ws, alice.token().unwrap(), ReadyFields::app());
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
    let create: v0::DataCreateServer = serde_json::from_value(json!({ "name": "Native test" })).unwrap();
    let created = alice.create_server(&create).await.expect("create server");
    let channel = created.channels.first().expect("default channel").id().to_owned();

    // Bob joins through an invite
    let invite = alice.create_invite(&channel).await.expect("invite");
    let code = serde_json::to_value(&invite).unwrap()["_id"].as_str().unwrap().to_owned();
    bob.join_invite(&code).await.expect("join");

    // Bob sends; Alice's socket delivers it into her store
    let send: v0::DataMessageSend =
        serde_json::from_value(json!({ "content": "مرحبا from **native** <@".to_owned() + &alice_user.id + ">" })).unwrap();
    let sent = bob.send_message(&channel, &send, Some(&random(16))).await.expect("send");
    let got = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(e) = events.recv().await {
            if let GatewayEvent::Event(e) = e {
                let changes = store.apply(*e);
                if changes.messages.contains(&channel) || store.messages.get(&channel).is_some_and(|l| l.by_id.contains_key(&sent.id)) {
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
        .messages(&channel, &serde_json::from_value(json!({ "limit": 50, "include_users": true })).unwrap())
        .await
        .expect("history");
    let (messages, users) = match page {
        v0::BulkMessageResponse::MessagesAndUsers { messages, users, .. } => (messages, users),
        v0::BulkMessageResponse::JustMessages(m) => (m, vec![]),
    };
    assert!(messages.iter().any(|m| m.id == sent.id));
    assert!(users.iter().any(|u| u.id == bob_user.id));
    eprintln!("live event seen: {got}; history has {} messages", messages.len());
    assert!(store.mention_count(&channel) >= 1 || !got, "mention counted");

    // React, edit, delete
    alice.react(&channel, &sent.id, "👍").await.expect("react");
    let edit: v0::DataEditMessage = serde_json::from_value(json!({ "content": "edited" })).unwrap();
    bob.edit_message(&channel, &sent.id, &edit).await.expect("edit");
    alice.ack(&channel, &sent.id).await.expect("ack");
    bob.delete_message(&channel, &sent.id).await.expect("delete");

    // Friends
    let bob_name = format!("{}#{}", bob_user.username, bob_user.discriminator);
    alice.send_friend_request(&bob_name).await.expect("friend request");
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
    assert!(store.friends().iter().any(|u| u.id == bob_user.id), "friendship arrived live");

    socket.stop();
    let mfa: v0::MFAResponse = serde_json::from_value(json!({ "password": alice_password })).unwrap();
    let ticket = alice.mfa_ticket(&mfa).await.expect("mfa ticket");
    alice.delete_server(&created.server.id, &ticket.token).await.expect("delete server");
    alice.logout().await.expect("logout");
    bob.logout().await.expect("logout");
}
