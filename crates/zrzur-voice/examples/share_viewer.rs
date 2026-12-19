//! What a viewer of a screen share gets, without a server or a second
//! account: one WebRTC connection sends a picture the way `screen.rs`
//! publishes a share (same codec, encoder, bitrate and frame rate), a second
//! one in the same program receives and decodes it like another person's
//! app. Writes the received pictures as PNG and prints their sharpness
//! (PSNR of the brightness against what was sent) and the bitrate.
//!
//!   cargo run -p zrzur-voice --example share_viewer -- <picture.png> <out dir> [vp8|vp9] [still|scroll] [seconds]
//!
//! "still": the same picture (text and slides); "scroll": the picture moves
//! 2 px a frame (a chat scrolling, a game panning).

use std::sync::Arc;
use std::time::{Duration, Instant};

use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::peer_connection::{AnswerOptions, OfferOptions, PeerConnectionState};
use livekit::webrtc::peer_connection_factory::native::PeerConnectionFactoryExt;
use livekit::webrtc::peer_connection_factory::{PeerConnectionFactory, RtcConfiguration};
use livekit::webrtc::prelude::*;
use livekit::webrtc::rtp_parameters::RtpEncodingParameters;
use livekit::webrtc::rtp_sender::VideoEncoderBackend;
use livekit::webrtc::rtp_transceiver::{RtpTransceiverDirection, RtpTransceiverInit};
use livekit::webrtc::video_frame::{I420Buffer, VideoBuffer, VideoFrame, VideoRotation};
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::VideoResolution;
use livekit::webrtc::video_stream::native::NativeVideoStream;
use livekit::webrtc::MediaType;
use futures_util::StreamExt;
use tokio::sync::mpsc;

fn i420_of_rgba(rgba: &[u8], w: u32, h: u32) -> I420Buffer {
    let mut b = I420Buffer::new(w, h);
    let (sy, su, sv) = b.strides();
    let (y, u, v) = b.data_mut();
    // libyuv's "ABGR" is R, G, B, A in memory
    yuv_helper::abgr_to_i420(rgba, w * 4, y, sy, u, su, v, sv, w as i32, h as i32);
    b
}

fn rgba_of_i420(b: &I420Buffer) -> Vec<u8> {
    let (w, h) = (b.width(), b.height());
    let (sy, su, sv) = b.strides();
    let (y, u, v) = b.data();
    let mut out = vec![0u8; (w * h * 4) as usize];
    yuv_helper::i420_to_abgr(y, sy, u, su, v, sv, &mut out, w * 4, w as i32, h as i32);
    out
}

/// A copy (the buffer is not Clone)
fn copy(b: &I420Buffer) -> I420Buffer {
    let mut c = I420Buffer::new(b.width(), b.height());
    let (y, u, v) = b.data();
    let (cy, cu, cv) = c.data_mut();
    cy.copy_from_slice(y);
    cu.copy_from_slice(u);
    cv.copy_from_slice(v);
    c
}

/// PSNR of the Y planes (dB); higher is sharper, about 40+ reads as clean text
fn psnr_y(a: &I420Buffer, b: &I420Buffer) -> f64 {
    let (w, h) = (a.width().min(b.width()), a.height().min(b.height()));
    let (ya, yb) = (a.data().0, b.data().0);
    let (sa, sb) = (a.strides().0 as usize, b.strides().0 as usize);
    let mut sum = 0f64;
    for r in 0..h as usize {
        for c in 0..w as usize {
            let d = ya[r * sa + c] as f64 - yb[r * sb + c] as f64;
            sum += d * d;
        }
    }
    let mse = sum / (w as f64 * h as f64);
    if mse == 0. { 99. } else { 10. * (255f64 * 255. / mse).log10() }
}

/// The source moved `dy` rows up (wrapping), as I420
fn shifted(src: &[u8], w: u32, h: u32, dy: u32) -> I420Buffer {
    let row = (w * 4) as usize;
    let cut = (dy % h) as usize * row;
    let mut moved = Vec::with_capacity(src.len());
    moved.extend_from_slice(&src[cut..]);
    moved.extend_from_slice(&src[..cut]);
    i420_of_rgba(&moved, w, h)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let pic = args.get(1).expect("picture.png");
    let out = std::path::PathBuf::from(args.get(2).expect("out dir"));
    let vp9 = args.get(3).map(|s| s == "vp9").unwrap_or(false);
    let scroll = args.get(4).map(|s| s == "scroll").unwrap_or(false);
    let seconds: u64 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(8);
    std::fs::create_dir_all(&out)?;

    let img = image::open(pic)?.to_rgba8();
    let (w, h) = (img.width() & !1, img.height() & !1);
    let img = image::imageops::crop_imm(&img, 0, 0, w, h).to_image();
    let src = img.into_raw();

    // as screen.rs: a screencast source, 60 fps, 10 Mbps for 1080p60
    let factory = PeerConnectionFactory::default();
    let source = NativeVideoSource::new(VideoResolution { width: w, height: h }, true);
    let track = factory.create_video_track("screen", source.clone());
    let a = factory.create_peer_connection(RtcConfiguration::default())?;
    let b = factory.create_peer_connection(RtcConfiguration::default())?;

    let (to_b, mut for_b) = mpsc::unbounded_channel();
    let (to_a, mut for_a) = mpsc::unbounded_channel();
    a.on_ice_candidate(Some(Box::new(move |c| {
        let _ = to_b.send(c);
    })));
    b.on_ice_candidate(Some(Box::new(move |c| {
        let _ = to_a.send(c);
    })));
    let (track_tx, mut track_rx) = mpsc::unbounded_channel();
    b.on_track(Some(Box::new(move |e| {
        if let MediaStreamTrack::Video(t) = e.track {
            let _ = track_tx.send(t);
        }
    })));

    let encoding = RtpEncodingParameters { active: true, max_bitrate: Some(10_000_000), max_framerate: Some(60.), ..Default::default() };
    let tr = a.add_transceiver(
        MediaStreamTrack::Video(track),
        RtpTransceiverInit { direction: RtpTransceiverDirection::SendOnly, stream_ids: vec!["s".into()], send_encodings: vec![encoding] },
    )?;
    let want = if vp9 { "video/VP9" } else { "video/VP8" };
    let codecs: Vec<_> = factory
        .get_rtp_sender_capabilities(MediaType::Video)
        .codecs
        .into_iter()
        .filter(|c| c.mime_type.eq_ignore_ascii_case(want) && c.sdp_fmtp_line.as_deref().is_none_or(|f| !f.contains("profile-id=2")))
        .collect();
    tr.set_codec_preferences(codecs)?;
    tr.sender().set_video_encoder_backend(VideoEncoderBackend::Software);

    let offer = a.create_offer(OfferOptions::default()).await?;
    a.set_local_description(offer.clone()).await?;
    b.set_remote_description(offer).await?;
    let answer = b.create_answer(AnswerOptions::default()).await?;
    b.set_local_description(answer.clone()).await?;
    a.set_remote_description(answer).await?;

    let (a2, b2) = (a.clone(), b.clone());
    tokio::spawn(async move {
        loop {
            tokio::select! {
                Some(c) = for_b.recv() => { let _ = b2.add_ice_candidate(c).await; }
                Some(c) = for_a.recv() => { let _ = a2.add_ice_candidate(c).await; }
                else => break,
            }
        }
    });

    // the sender: 60 pictures a second
    let started = Instant::now();
    let sent: Arc<parking_lot::Mutex<Vec<(i64, I420Buffer)>>> = Arc::default();
    {
        let (source, src, sent) = (source.clone(), src.clone(), sent.clone());
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_micros(16_667));
            let still = i420_of_rgba(&src, w, h);
            let mut n = 0u32;
            loop {
                tick.tick().await;
                let buf = if scroll { shifted(&src, w, h, n * 2) } else { copy(&still) };
                let ts = started.elapsed().as_micros() as i64;
                if scroll {
                    let mut s = sent.lock();
                    s.push((ts, shifted(&src, w, h, n * 2)));
                    if s.len() > 240 {
                        s.remove(0);
                    }
                }
                source.capture_frame(&VideoFrame { rotation: VideoRotation::VideoRotation0, timestamp_us: ts, frame_metadata: None, buffer: buf });
                n += 1;
            }
        });
    }

    let track = tokio::time::timeout(Duration::from_secs(10), track_rx.recv()).await?.expect("no track");
    let mut stream = NativeVideoStream::new(track);
    let still = i420_of_rgba(&src, w, h);
    let mut frames = 0u32;
    let mut next_report = Duration::from_secs(1);
    let mut saved = 0;
    let mut last_bytes = 0u64;
    let mut last_at = Instant::now();
    while let Ok(Some(frame)) = tokio::time::timeout(Duration::from_secs(5), stream.next()).await {
        frames += 1;
        let t = started.elapsed();
        if t >= next_report {
            let got = frame.buffer.to_i420();
            let reference = if scroll {
                let s = sent.lock();
                s.iter().min_by_key(|(ts, _)| (ts - frame.timestamp_us).abs()).map(|(_, b)| copy(b))
            } else {
                Some(copy(&still))
            };
            let q = reference.as_ref().map(|r| psnr_y(r, &got)).unwrap_or(0.);
            let mut bytes = 0u64;
            for s in a.get_stats().await.unwrap_or_default() {
                if let livekit::webrtc::stats::RtcStats::OutboundRtp(o) = s {
                    bytes = bytes.max(o.sent.bytes_sent);
                }
            }
            let kbps = (bytes.saturating_sub(last_bytes)) as f64 * 8. / last_at.elapsed().as_secs_f64() / 1000.;
            (last_bytes, last_at) = (bytes, Instant::now());
            println!("{:>4.1}s  {}x{}  {:>3} fps  {:>6.0} kbps  PSNR {:.1} dB", t.as_secs_f64(), got.width(), got.height(), frames, kbps, q);
            frames = 0;
            if [1u64, 3, seconds].contains(&next_report.as_secs()) {
                let img = image::RgbaImage::from_raw(got.width(), got.height(), rgba_of_i420(&got)).unwrap();
                img.save(out.join(format!("viewer-{}-{}-{}s.png", if vp9 { "vp9" } else { "vp8" }, if scroll { "scroll" } else { "still" }, next_report.as_secs())))?;
                saved += 1;
            }
            next_report += Duration::from_secs(1);
            if t.as_secs() >= seconds {
                break;
            }
        }
    }
    println!("saved {saved} pictures; state {:?}", a.connection_state() == PeerConnectionState::Connected);
    a.close();
    b.close();
    Ok(())
}
