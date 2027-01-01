//! A streamed activity in an end-to-end encrypted call, on a LiveKit of its
//! own (`livekit-server --dev`): somebody with the call's key sees it, the
//! server and somebody without the key do not.
//!
//! Skipped unless `ZRZUR_LIVEKIT` (its address) and `ZRZUR_LIVEKIT_TOKENS`
//! (three join tokens for one room, with commas between) are set.
#![cfg(feature = "screen")]

use std::time::Duration;

use futures_util::StreamExt;
use livekit::e2ee::EncryptionType;
use livekit::prelude::*;
use livekit::webrtc::prelude::*;
use livekit::webrtc::video_stream::native::NativeVideoStream;
use tokio::sync::mpsc::UnboundedReceiver;
use zrzur_voice::e2ee::{CallKeys, FirstKey};
use zrzur_voice::screen::{self, Content, Got, Limit, What};

async fn join(url: &str, token: &str, key: Option<u8>) -> (Room, UnboundedReceiver<RoomEvent>) {
    let keys = key.map(|k| {
        CallKeys::new(FirstKey {
            key: vec![k; 32],
            epoch: 3,
        })
    });
    let mut options = RoomOptions::default();
    #[allow(deprecated)]
    {
        options.e2ee = keys.as_ref().map(|k| k.options());
    }
    let (room, events) = Room::connect(url, token, options).await.expect("joins");
    if keys.is_some() {
        room.e2ee_manager().set_enabled(true);
    }
    (room, events)
}

/// How the track says it is sent, and how many whole green pictures came
async fn sees(events: &mut UnboundedReceiver<RoomEvent>) -> (EncryptionType, usize) {
    let (track, sent) = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Some(RoomEvent::TrackSubscribed {
                track: RemoteTrack::Video(t),
                publication,
                ..
            }) = events.recv().await
            {
                break (t, publication.encryption_type());
            }
        }
    })
    .await
    .expect("the stream is announced");
    let mut pictures = NativeVideoStream::new(track.rtc_track());
    let mut good = 0;
    let _ = tokio::time::timeout(Duration::from_secs(6), async {
        while let Some(f) = pictures.next().await {
            let b = f.buffer.to_i420();
            let (y, u, v) = b.data();
            let near = |a: u8, b: u8| a.abs_diff(b) < 12;
            // B 60, G 160, R 20 in BT.601
            if b.width() > 200
                && near(y[y.len() / 2], 105)
                && near(u[u.len() / 2], 105)
                && near(v[v.len() / 2], 72)
            {
                good += 1;
            }
        }
    })
    .await;
    (sent, good)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_streamed_activity_is_encrypted_with_its_call() {
    let (Ok(url), Ok(tokens)) = (
        std::env::var("ZRZUR_LIVEKIT"),
        std::env::var("ZRZUR_LIVEKIT_TOKENS"),
    ) else {
        eprintln!("ZRZUR_LIVEKIT / ZRZUR_LIVEKIT_TOKENS not set: skipped");
        return;
    };
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let t: Vec<&str> = tokens.split(',').collect();
    let (player, _a) = join(&url, t[0], Some(7)).await;
    let (friend, mut b) = join(&url, t[1], Some(7)).await;
    let (stranger, mut c) = join(&url, t[2], None).await;
    let page = [60u8, 160, 20, 255].repeat(640 * 360);
    let pictures = Box::new(move |give: &mut dyn FnMut(&[u8], u32, u32, u32)| {
        give(&page, 640 * 4, 640, 360);
        Got::New
    });
    let share = screen::start(
        &player,
        What::Activity(pictures),
        Limit::BASIC,
        Content::Motion,
        None,
    )
    .await
    .expect("streams");
    let (friend_sees, stranger_sees) = tokio::join!(sees(&mut b), sees(&mut c));
    eprintln!("with the key {friend_sees:?}, without {stranger_sees:?}");
    assert_eq!(friend_sees.0, EncryptionType::Gcm);
    assert!(friend_sees.1 > 30, "whoever has the key sees it");
    assert_eq!(stranger_sees, (EncryptionType::Gcm, 0), "nobody else does");
    drop(share);
    for r in [player, friend, stranger] {
        let _ = r.close().await;
    }
}
