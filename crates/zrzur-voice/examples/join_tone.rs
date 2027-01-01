//! Joins a voice channel headless and plays a tone that pulses (half a
//! second on, half off) for a while: a second person in a call for checks
//! of the desktop's call view.
//!
//! `ZRZUR_STACK=http://127.0.0.1:54702 ZRZUR_CREDS=<creds.json> cargo run -p zrzur-voice --example join_tone -- <channel> [account key, default b] [seconds, default 60]`
//!
//! The token is read from the creds file (`<key>.token`, `<key>.user`) and
//! never printed. `ZRZUR_SHARE=1` also shares the main screen.

use std::time::Duration;

use zrzur_core::Api;
use zrzur_voice::{Settings, Voice};

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let mut args = std::env::args().skip(1);
    let channel = args
        .next()
        .ok_or_else(|| anyhow::anyhow!("channel id needed"))?;
    let key = args.next().unwrap_or_else(|| "b".into());
    let secs: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(60);
    let base = std::env::var("ZRZUR_STACK")?;
    let creds: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(std::env::var("ZRZUR_CREDS")?)?)?;
    let api = Api::new(&base).with_token(creds[&key]["token"].as_str());
    let user = creds[&key]["user"].as_str().unwrap_or_default().to_owned();
    let node = api
        .config()
        .await
        .ok()
        .and_then(|c| c.voice_nodes().into_iter().next())
        .map(|n| n.name);

    let voice = Voice::new(Settings::default());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let call = voice
        .joining(&channel, node, Default::default())
        .headless()
        .connect(api, user, tx)
        .await?;
    tokio::spawn(async move {
        while let Some(e) = rx.recv().await {
            println!("{e:?}");
        }
    });
    // `ZRZUR_SHARE=1`: also share the main screen (a remote video for checks)
    let _share = if std::env::var("ZRZUR_SHARE").is_ok() {
        let share = call
            .share_screen(
                zrzur_voice::screen::Kind::Screen,
                None,
                zrzur_voice::screen::Limit::BASIC,
                zrzur_voice::screen::Content::Motion,
            )
            .await;
        println!(
            "share: {:?}",
            share.as_ref().map(|s| s.limit).map_err(|e| e.to_string())
        );
        share.ok()
    } else {
        None
    };
    let frames = call.frames();
    let mut tick = tokio::time::interval(Duration::from_millis(10));
    let mut n = 0usize;
    for i in 0..secs * 100 {
        tick.tick().await;
        let on = (i / 50) % 2 == 0;
        let frame: Vec<i16> = (0..480)
            .map(|k| {
                let t = (n + k) as f32 / 48_000.0;
                if on {
                    ((2.0 * std::f32::consts::PI * 330.0 * t).sin() * 0.25 * 32767.0) as i16
                } else {
                    0
                }
            })
            .collect();
        n += 480;
        let _ = frames.send(frame).await;
    }
    call.leave().await;
    Ok(())
}
