//! A real call on the local Zrzur stack (API + LiveKit): two accounts join
//! the same voice channel, each sees the other, and a tone sent by the
//! first one arrives at the second.
//!
//! Skipped unless `ZRZUR_STACK` (the API) and `ZRZUR_CREDS` (a JSON file
//! with `a.token`, `a.user`, `b.token`, `b.user`, `server`) are set:
//!
//! `ZRZUR_STACK=http://127.0.0.1:54702 ZRZUR_CREDS=<creds.json> cargo test -p zrzur-voice --test stack -- --nocapture`
//!
//! A voice channel named `voice-test` is made in the server when there is
//! none. The tokens are read from the file and never printed.

use std::time::Duration;

use tokio::sync::mpsc;
use zrzur_core::Api;
use zrzur_core::models as v0;
use zrzur_voice::{CallEvent, Settings, Voice};

struct Who {
    api: Api,
    user: String,
}

fn setup() -> Option<(Who, Who, String)> {
    let base = std::env::var("ZRZUR_STACK").ok()?;
    let creds = std::env::var("ZRZUR_CREDS").ok()?;
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(creds).ok()?).ok()?;
    let who = |k: &str| Who {
        api: Api::new(&base).with_token(v[k]["token"].as_str()),
        user: v[k]["user"].as_str().unwrap_or_default().to_owned(),
    };
    Some((who("a"), who("b"), v["server"].as_str()?.to_owned()))
}

/// A voice channel of the server (made if there is none)
async fn voice_channel(api: &Api, server: &str) -> String {
    // as plain JSON: the typed server answer does not decode on this stack
    let sv: serde_json::Value = api
        .get(&format!("/servers/{server}"))
        .await
        .expect("server");
    for id in sv["channels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c.as_str())
    {
        let c: serde_json::Value = api.get(&format!("/channels/{id}")).await.expect("channel");
        if c.get("voice").is_some_and(|v| !v.is_null()) {
            return id.to_owned();
        }
    }
    let data: v0::DataCreateServerChannel = serde_json::from_value(serde_json::json!({
        "type": "Voice", "name": "voice-test"
    }))
    .expect("channel data");
    api.create_channel(server, &data)
        .await
        .expect("create voice channel")
        .id()
        .to_owned()
}

/// Waits for an event matching `f`, up to `secs`
async fn wait_for(
    rx: &mut mpsc::UnboundedReceiver<CallEvent>,
    secs: u64,
    f: impl Fn(&CallEvent) -> bool,
) -> bool {
    let until = tokio::time::Instant::now() + Duration::from_secs(secs);
    loop {
        match tokio::time::timeout_at(until, rx.recv()).await {
            Ok(Some(e)) if f(&e) => return true,
            Ok(Some(_)) => continue,
            _ => return false,
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_people_hear_each_other() {
    let Some((a, b, server)) = setup() else {
        eprintln!("ZRZUR_STACK / ZRZUR_CREDS not set: skipped");
        return;
    };
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let channel = voice_channel(&a.api, &server).await;
    let node = a
        .api
        .config()
        .await
        .ok()
        .and_then(|c| c.voice_nodes().into_iter().next())
        .map(|n| n.name);
    eprintln!("voice channel {channel}, node {node:?}");

    let va = Voice::new(Settings::default());
    let vb = Voice::new(Settings::default());
    let (ta, mut ra) = mpsc::unbounded_channel();
    let (tb, mut rb) = mpsc::unbounded_channel();

    let call_a = va
        .joining(&channel, node.clone(), Default::default())
        .headless()
        .connect(a.api.clone(), a.user.clone(), ta)
        .await
        .expect("a joins");
    let call_b = vb
        .joining(&channel, node.clone(), Default::default())
        .headless()
        .connect(b.api.clone(), b.user.clone(), tb)
        .await
        .expect("b joins");

    // each one sees the other: a hears that b came, b found a already there
    let (au, bu) = (a.user.clone(), b.user.clone());
    let b_seen_by_a = wait_for(&mut ra, 15, |e| {
        matches!(e, CallEvent::Joined(p) if p.id == bu)
            || matches!(e, CallEvent::Connected(l) if l.iter().any(|p| p.id == bu))
    })
    .await;
    let a_seen_by_b = wait_for(&mut rb, 15, |e| {
        matches!(e, CallEvent::Connected(l) if l.iter().any(|p| p.id == au))
            || matches!(e, CallEvent::Joined(p) if p.id == au)
    })
    .await;
    assert!(b_seen_by_a, "a did not see b join");
    assert!(a_seen_by_b, "b did not see a in the call");

    // a sends a 440 Hz tone, 10 ms frames, for up to 10 s; b measures what
    // waits to be played for a
    let frames = call_a.frames();
    let sender = tokio::spawn(async move {
        let mut n = 0usize;
        let mut tick = tokio::time::interval(Duration::from_millis(10));
        for _ in 0..1000 {
            tick.tick().await;
            let frame: Vec<i16> = (0..480)
                .map(|i| {
                    let t = (n + i) as f32 / 48_000.0;
                    ((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.3 * 32767.0) as i16
                })
                .collect();
            n += 480;
            if frames.send(frame).await.is_err() {
                break;
            }
        }
    });
    let shared_b = vb.shared().clone();
    let mut best = 0f32;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if let Some(level) = shared_b.heard_level(&a.user) {
            best = best.max(level);
            if best > 0.05 {
                break;
            }
        }
    }
    sender.abort();
    eprintln!("tone level heard at b: {best:.3} (sent 0.212 RMS)");
    assert!(best > 0.05, "b heard no sound from a ({best})");

    call_a.leave().await;
    // b sees a leave
    let a_left = wait_for(
        &mut rb,
        15,
        |e| matches!(e, CallEvent::Left(id) if *id == au),
    )
    .await;
    assert!(a_left, "b did not see a leave");
    call_b.leave().await;
}
