//! Do the colours of a shared screen survive a browser? One WebRTC
//! connection between this program and a page in Chrome (or Edge), no
//! server: this program sends a test picture the way `screen.rs` shares a
//! screen (the same conversion, codec and software encoder) and the page
//! sends back a canvas with the same picture. Both sides measure the colour
//! patches they receive, so a wrong colour matrix or range on either side
//! shows as numbers.
//!
//!   cargo run -p zrzur-voice --example chrome_colours -- <picture.png> [vp9|vp8|h264] [port]
//!
//! Then open `http://127.0.0.1:<port>/` in the browser. The picture is ten
//! colour patches across the top 500 rows of a 1280x720 image (see
//! `PATCHES`), as `in.png` in the journal entry of 2026-12-18.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use livekit::webrtc::MediaType;
use livekit::webrtc::peer_connection_factory::native::PeerConnectionFactoryExt;
use livekit::webrtc::peer_connection_factory::{PeerConnectionFactory, RtcConfiguration};
use livekit::webrtc::prelude::*;
use livekit::webrtc::rtp_parameters::RtpEncodingParameters;
use livekit::webrtc::rtp_sender::VideoEncoderBackend;
use livekit::webrtc::rtp_transceiver::{RtpTransceiverDirection, RtpTransceiverInit};
use livekit::webrtc::video_frame::{VideoFrame, VideoRotation};
use livekit::webrtc::video_source::VideoResolution;
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_stream::native::NativeVideoStream;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const PATCHES: [(&str, [u8; 3]); 10] = [
    ("red", [255, 0, 0]),
    ("green", [0, 255, 0]),
    ("blue", [0, 0, 255]),
    ("pink E0195A", [0xE0, 0x19, 0x5A]),
    ("grey 808080", [128, 128, 128]),
    ("black", [0, 0, 0]),
    ("white", [255, 255, 255]),
    ("yellow", [255, 255, 0]),
    ("dark 313338", [0x31, 0x33, 0x38]),
    ("dark 1E1F22", [0x1E, 0x1F, 0x22]),
];

/// The mean colour of each patch in a BGRA picture of the test image's shape
fn measure(bgra: &[u8], w: u32, h: u32) -> Vec<[u32; 3]> {
    let bw = w / 10;
    (0..10)
        .map(|i| {
            let (mut s, mut n) = ([0u32; 3], 0u32);
            for y in (h * 200 / 720)..(h * 300 / 720) {
                for x in (i * bw + bw / 4)..(i * bw + bw * 3 / 4) {
                    let p = ((y * w + x) * 4) as usize;
                    s[0] += bgra[p + 2] as u32;
                    s[1] += bgra[p + 1] as u32;
                    s[2] += bgra[p] as u32;
                    n += 1;
                }
            }
            [s[0] / n, s[1] / n, s[2] / n]
        })
        .collect()
}

fn table(title: &str, got: &[[u32; 3]]) -> String {
    let mut out = format!("{title}\n");
    for ((name, want), g) in PATCHES.iter().zip(got) {
        out += &format!(
            "  {name:<12} sent {:3} {:3} {:3}  got {:3} {:3} {:3}\n",
            want[0], want[1], want[2], g[0], g[1], g[2]
        );
    }
    out
}

const PAGE: &str = r##"<!doctype html><meta charset=utf-8><title>colours</title>
<body style="background:#222;color:#eee;font:13px monospace">
<video id=v autoplay muted playsinline style="width:640px"></video><pre id=o>connecting</pre>
<script>
const say = t => { o.textContent += "\n" + t; };
const cols = ["#ff0000","#00ff00","#0000ff","#e0195a","#808080","#000000","#ffffff","#ffff00","#313338","#1e1f22"];
(async () => {
  const codec = new URLSearchParams(location.search).get("c") || "vp9";
  const offer = await (await fetch("/offer")).text();
  const pc = new RTCPeerConnection();
  const cv = document.createElement("canvas"); cv.width = 1280; cv.height = 720;
  const g = cv.getContext("2d");
  let tick = 0;
  const draw = () => {
    cols.forEach((c, i) => { g.fillStyle = c; g.fillRect(i * 128, 0, 128, 500); });
    for (let x = 0; x < 1280; x++) { const v = Math.round(x * 255 / 1279); g.fillStyle = `rgb(${v},${v},${v})`; g.fillRect(x, 500, 1, 220); }
    g.fillStyle = (tick++ & 1) ? "#000" : "#010101"; g.fillRect(0, 719, 1, 1);
  };
  draw(); setInterval(draw, 33);
  const stream = cv.captureStream(30);
  pc.ontrack = e => { v.srcObject = new MediaStream([e.track]); };
  await pc.setRemoteDescription({ type: "offer", sdp: offer });
  await pc.setLocalDescription(await pc.createAnswer());
  // the browser's own share: a second connection it offers
  const up = new RTCPeerConnection();
  const t = up.addTransceiver(stream.getVideoTracks()[0], { direction: "sendonly" });
  const caps = RTCRtpSender.getCapabilities("video").codecs.filter(c => c.mimeType.toLowerCase() === "video/" + codec && !(c.sdpFmtpLine || "").includes("profile-id=2"));
  t.setCodecPreferences(caps);
  await up.setLocalDescription(await up.createOffer());
  await new Promise(r => { if (up.iceGatheringState === "complete") r(); up.onicegatheringstatechange = () => { if (up.iceGatheringState === "complete") r(); }; });
  const upAnswer = await (await fetch("/up", { method: "POST", body: up.localDescription.sdp })).text();
  await up.setRemoteDescription({ type: "answer", sdp: upAnswer });
  await new Promise(r => { if (pc.iceGatheringState === "complete") r(); pc.onicegatheringstatechange = () => { if (pc.iceGatheringState === "complete") r(); }; });
  await fetch("/answer", { method: "POST", body: pc.localDescription.sdp });
  say("answer sent");
  await new Promise(r => setTimeout(r, 6000));
  const w = v.videoWidth, h = v.videoHeight;
  const c2 = document.createElement("canvas"); c2.width = w; c2.height = h;
  const g2 = c2.getContext("2d"); g2.drawImage(v, 0, 0, w, h);
  const d = g2.getImageData(0, 0, w, h).data;
  const names = ["red","green","blue","pink E0195A","grey 808080","black","white","yellow","dark 313338","dark 1E1F22"];
  let out = `browser received ${w}x${h}\n`;
  const bw = Math.floor(w / 10);
  for (let i = 0; i < 10; i++) {
    let s = [0,0,0], n = 0;
    for (let y = Math.floor(h*200/720); y < Math.floor(h*300/720); y++) for (let x = i*bw + bw/4|0; x < i*bw + bw*3/4; x++) { const p = (y*w + x)*4; s[0]+=d[p]; s[1]+=d[p+1]; s[2]+=d[p+2]; n++; }
    const want = cols[i].match(/\w\w/g).map(x => parseInt(x, 16));
    out += `  ${names[i].padEnd(12)} sent ${want.map(x=>String(x).padStart(3)).join(" ")}  got ${s.map(x=>String(Math.floor(x/n)).padStart(3)).join(" ")}\n`;
  }
  const stats = await pc.getStats();
  stats.forEach(r => {
    if (r.type === "inbound-rtp" && r.kind === "video") out += `browser decoder: ${r.decoderImplementation} power-efficient ${r.powerEfficientDecoder} codec ${stats.get(r.codecId)?.mimeType} ${stats.get(r.codecId)?.sdpFmtpLine || ""}\n`;
  });
  const ustats = await up.getStats();
  ustats.forEach(r => {
    if (r.type === "outbound-rtp" && r.kind === "video") out += `browser encoder: ${r.encoderImplementation} codec ${ustats.get(r.codecId)?.mimeType}\n`;
  });
  say(out);
  await fetch("/result", { method: "POST", body: out });
})().catch(e => { say("error " + e); fetch("/result", { method: "POST", body: "error " + e }); });
</script>"##;

async fn http(
    listener: &tokio::net::TcpListener,
) -> anyhow::Result<(String, String, tokio::net::TcpStream)> {
    let (mut s, _) = listener.accept().await?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    loop {
        let n = s.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..end]).to_string();
            let len = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            while buf.len() < end + 4 + len {
                let n = s.read(&mut tmp).await?;
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let path = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let body = String::from_utf8_lossy(&buf[end + 4..]).to_string();
            return Ok((path, body, s));
        }
    }
    anyhow::bail!("closed")
}

async fn reply(mut s: tokio::net::TcpStream, kind: &str, body: &str) {
    let _ = s
        .write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes())
        .await;
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let img = image::open(args.get(1).expect("picture.png"))?.to_rgba8();
    let codec = args.get(2).cloned().unwrap_or_else(|| "vp9".into());
    let port: u16 = args.get(3).and_then(|p| p.parse().ok()).unwrap_or(8799);
    let (w, h) = (img.width() & !1, img.height() & !1);
    // as the capturer gives it: B, G, R, A
    let bgra: Vec<u8> = img.pixels().flat_map(|p| [p[2], p[1], p[0], 255]).collect();

    let factory = PeerConnectionFactory::default();
    let source = NativeVideoSource::new(
        VideoResolution {
            width: w,
            height: h,
        },
        true,
    );
    let track = factory.create_video_track("screen", source.clone());
    let pc = factory.create_peer_connection(RtcConfiguration::default())?;
    let (track_tx, mut track_rx) = tokio::sync::mpsc::unbounded_channel();
    let up = factory.create_peer_connection(RtcConfiguration::default())?;
    up.on_track(Some(Box::new(move |e| {
        if let MediaStreamTrack::Video(t) = e.track {
            let _ = track_tx.send(t);
        }
    })));
    let want = format!("video/{codec}");
    // as the app: sent and read in the matrix of the codec (`ZRZUR_MATRIX=601`
    // sends and reads BT.601 whatever the codec: the app before 2026-12-18)
    let matrix = if std::env::var("ZRZUR_MATRIX").is_ok_and(|v| v == "601") {
        zrzur_voice::Matrix::Bt601
    } else {
        zrzur_voice::Matrix::of_codec(&want)
    };
    println!("colour matrix {matrix:?}");
    let codecs: Vec<_> = factory
        .get_rtp_sender_capabilities(MediaType::Video)
        .codecs
        .into_iter()
        .filter(|c| {
            c.mime_type.eq_ignore_ascii_case(&want)
                && c.sdp_fmtp_line
                    .as_deref()
                    .is_none_or(|f| !f.contains("profile-id=2"))
        })
        .collect();
    let encoding = RtpEncodingParameters {
        active: true,
        max_bitrate: Some(10_000_000),
        max_framerate: Some(30.),
        ..Default::default()
    };
    let send = pc.add_transceiver(
        MediaStreamTrack::Video(track),
        RtpTransceiverInit {
            direction: RtpTransceiverDirection::SendOnly,
            stream_ids: vec!["s".into()],
            send_encodings: vec![encoding],
        },
    )?;
    send.set_codec_preferences(codecs.clone())?;
    send.sender()
        .set_video_encoder_backend(VideoEncoderBackend::Software);

    // no candidates in the offer: this side checks the browser's (its
    // answer has them), the browser learns this side's address from that
    let offer = pc.create_offer(OfferOptions::default()).await?;
    let offer_sdp = offer.to_string();
    pc.set_local_description(offer).await?;

    // the test picture, 30 times a second, converted as screen.rs does
    {
        let (source, bgra) = (source.clone(), Arc::new(bgra));
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(33));
            loop {
                tick.tick().await;
                let Some(buffer) = zrzur_voice::screen::bgra_to_i420(&bgra, w * 4, w, h, matrix)
                else {
                    return;
                };
                source.capture_frame(&VideoFrame {
                    rotation: VideoRotation::VideoRotation0,
                    timestamp_us: 0,
                    frame_metadata: None,
                    buffer,
                });
            }
        });
    }

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    println!(
        "open http://127.0.0.1:{port}/?c={} in the browser",
        codec.to_lowercase()
    );
    loop {
        let (path, body, s) = http(&listener).await?;
        if path.starts_with("/offer") {
            reply(s, "text/plain", &offer_sdp).await;
        } else if path.starts_with("/up") {
            up.set_remote_description(SessionDescription::parse(&body, SdpType::Offer)?)
                .await?;
            let answer = up.create_answer(AnswerOptions::default()).await?;
            let sdp = answer.to_string();
            up.set_local_description(answer).await?;
            reply(s, "text/plain", &sdp).await;
        } else if path.starts_with("/answer") {
            reply(s, "text/plain", "ok").await;
            pc.set_remote_description(SessionDescription::parse(&body, SdpType::Answer)?)
                .await?;
            // what this program receives from the browser, as the app draws it
            let mut rx = std::mem::replace(&mut track_rx, tokio::sync::mpsc::unbounded_channel().1);
            tokio::spawn(async move {
                let Some(t) = rx.recv().await else { return };
                println!("track from the browser");
                let mut stream = NativeVideoStream::new(t);
                let mut n = 0;
                while let Some(frame) = stream.next().await {
                    n += 1;
                    if n == 90 {
                        let mut i420 = frame.buffer.to_i420();
                        let (fw, fh, px) = zrzur_voice::video::to_bgra(&mut i420, 4096, matrix);
                        print!(
                            "{}",
                            table(
                                &format!(
                                    "app received from the browser {fw}x{fh} (buffer {:?})",
                                    frame.buffer.buffer_type()
                                ),
                                &measure(&px, fw, fh)
                            )
                        );
                    }
                }
            });
        } else if path.starts_with("/result") {
            reply(s, "text/plain", "ok").await;
            println!("{body}");
            tokio::time::sleep(Duration::from_secs(1)).await;
            break;
        } else {
            reply(s, "text/html; charset=utf-8", PAGE).await;
        }
    }
    pc.close();
    Ok(())
}
