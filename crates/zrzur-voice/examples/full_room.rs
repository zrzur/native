//! A full voice room, measured: `speakers` people talk at once into a local
//! LiveKit server, `listener` joins as the app does and prints what it costs.
//!
//!   cargo run -p zrzur-voice --example full_room -- speakers <ws url> <tokens file> <seconds>
//!   cargo run -p zrzur-voice --example full_room -- listener <ws url> <token file> <seconds>
//!
//! One token a line. Run them as two programs, so the listener's processor
//! time is its own. No sound is played and no microphone is opened.

use std::collections::HashMap;
use std::time::Duration;

use livekit::options::{AudioEncoding, TrackPublishOptions};
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::stats::RtcStats;
use zrzur_voice::{Call, Shared};

const FRAME: usize = 480;

/// One speaker in the room with a microphone, silent yet
async fn join(url: &str, token: &str) -> anyhow::Result<(Room, NativeAudioSource)> {
    let mut options = RoomOptions::default();
    options.auto_subscribe = false;
    let (room, mut events) = Room::connect(url, token, options).await?;
    tokio::spawn(async move { while events.recv().await.is_some() {} });
    let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 100);
    let mic =
        LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source.clone()));
    // as the app publishes a microphone (call.rs `publish_options`)
    let publish = TrackPublishOptions {
        source: TrackSource::Microphone,
        dtx: false,
        red: true,
        audio_encoding: Some(AudioEncoding {
            max_bitrate: 64_000,
        }),
        ..Default::default()
    };
    room.local_participant()
        .publish_track(LocalTrack::Audio(mic), publish)
        .await?;
    Ok((room, source))
}

async fn speak(room: Room, source: NativeAudioSource, n: usize, secs: u64) -> anyhow::Result<()> {
    let mut tick = tokio::time::interval(Duration::from_millis(10));
    let pitch = 110. + 7. * n as f32;
    for block in 0..secs * 100 {
        tick.tick().await;
        let at = block as usize * FRAME;
        let data: Vec<i16> = (0..FRAME)
            .map(|k| {
                let t = (at + k) as f32 / 48_000.;
                // syllables: a voice is never one steady tone
                let syllable = (t * 4. + n as f32).sin().max(0.);
                ((t * pitch * std::f32::consts::TAU).sin() * syllable * 8_000.) as i16
            })
            .collect();
        source
            .capture_frame(&AudioFrame {
                data: data.into(),
                sample_rate: 48_000,
                num_channels: 1,
                samples_per_channel: FRAME as u32,
            })
            .await?;
    }
    room.close().await?;
    Ok(())
}

/// Processor seconds this program has used
#[cfg(windows)]
fn processor() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut a, mut b, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let secs =
        |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
    // SAFETY: four local out values, this process's own handle
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut kernel, &mut user);
    }
    secs(kernel) + secs(user)
}
#[cfg(not(windows))]
fn processor() -> f64 {
    0.
}

/// People heard, bytes, and samples made up because none came
async fn received(room: &Room) -> (usize, u64, u64, u64) {
    let (mut people, mut bytes, mut made_up, mut all) = (0, 0, 0, 0);
    if let Ok(stats) = room.get_stats().await {
        for s in stats.subscriber_stats {
            if let RtcStats::InboundRtp(i) = s {
                people += (i.inbound.bytes_received > 0) as usize;
                bytes += i.inbound.bytes_received;
                made_up += i.inbound.concealed_samples;
                all += i.inbound.total_samples_received;
            }
        }
    }
    (people, bytes, made_up, all)
}

#[tokio::main(flavor = "multi_thread", worker_threads = 8)]
async fn main() -> anyhow::Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [role, url, file, secs] = &args[..] else {
        anyhow::bail!("speakers|listener <ws url> <tokens file> <seconds>")
    };
    let secs: u64 = secs.parse()?;
    let tokens: Vec<String> = std::fs::read_to_string(file)?
        .lines()
        .map(str::to_owned)
        .filter(|l| !l.is_empty())
        .collect();
    if role == "speakers" {
        // eight at a time: a hundred at once choke this program, not the server
        let mut inside = Vec::new();
        for (group, tokens) in tokens.chunks(8).enumerate() {
            let joining: Vec<_> = tokens
                .iter()
                .cloned()
                .map(|token| {
                    let url = url.clone();
                    tokio::spawn(async move { join(&url, &token).await })
                })
                .collect();
            for (k, one) in joining.into_iter().enumerate() {
                match one.await? {
                    Ok(speaker) => inside.push(speaker),
                    Err(e) => println!("speaker {} did not get in: {e:#}", group * 8 + k),
                }
            }
        }
        println!("speakers inside: {} of {}", inside.len(), tokens.len());
        // the script starts the listener once everybody is there
        std::fs::write(format!("{file}.ready"), inside.len().to_string())?;
        let talking: Vec<_> = inside
            .into_iter()
            .enumerate()
            .map(|(n, (room, source))| tokio::spawn(speak(room, source, n, secs)))
            .collect();
        for one in talking {
            if let Err(e) = one.await? {
                println!("a speaker stopped: {e:#}");
            }
        }
        return Ok(());
    }
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move { while rx.recv().await.is_some() {} });
    let began = std::time::Instant::now();
    let call = Call::connect(
        "room".into(),
        "listener".into(),
        url,
        &tokens[0],
        Shared::new(),
        None,
        HashMap::new(),
        Default::default(),
        tx,
        None,
    )
    .await?;
    println!("joined in {} ms", began.elapsed().as_millis());
    // everyone's sound arrives first
    tokio::time::sleep(Duration::from_secs(5)).await;
    let (cpu, at, first) = (
        processor(),
        std::time::Instant::now(),
        received(&call.room()).await,
    );
    tokio::time::sleep(Duration::from_secs(secs)).await;
    let (took, now) = (at.elapsed().as_secs_f64(), received(&call.room()).await);
    println!("people heard: {}", now.0);
    println!(
        "processor: {:.1} % of one core",
        (processor() - cpu) / took * 100.
    );
    println!(
        "download: {:.0} kbit/s",
        (now.1 - first.1) as f64 * 8. / took / 1000.
    );
    println!(
        "sound made up because none came: {:.2} %",
        (now.2 - first.2) as f64 * 100. / (now.3 - first.3).max(1) as f64
    );
    call.leave().await;
    Ok(())
}
