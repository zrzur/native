//! The connection details of a call (the panel behind "Voice connected"),
//! from two readings of WebRTC's statistics a second apart. Ported from the
//! web's `rtc/connectionStats.ts` (summarize, the candidate pair, the
//! connection type, bitrates, the screen share's shortfall),
//! `rtc/connectionStatsWatch.ts` (track labels, the readings) and the loss
//! and verdict of `rtc/weakNetworkWatch.ts` / `rtc/weakNetwork.ts`.

use std::collections::HashMap;
use std::time::Instant;

use livekit::prelude::*;
use livekit::webrtc::stats::{
    IceCandidatePairState, IceCandidateType, IceServerTransportProtocol, QualityLimitationReason,
    RtcStats,
};

/// What a track of the call is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Microphone,
    Camera,
    Screen,
    ScreenAudio,
    Unknown,
}

/// A size box and frame rate a video should reach
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub width: u32,
    pub height: u32,
    pub fps: Option<f64>,
}

/// What a track is, for naming it: whose (None: our own), and for a screen
/// its target (our pick, or the largest layer someone else publishes)
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub source: Source,
    pub who: Option<String>,
    pub target: Option<Target>,
}

/// good / weak / bad by the server's weak-connection thresholds
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Good,
    Weak,
    Bad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    Udp,
    Tcp,
    Relay,
}

/// Why a screen share is below its target
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortfall {
    Upload,
    Cpu,
    Static,
    Connection,
    Sender,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Audio,
    Video,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub kind: Kind,
    /// Sent (true) or received
    pub out: bool,
    pub label: Label,
    /// Bits per second over the last reading
    pub bitrate: Option<f64>,
    pub codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub limitation: Option<QualityLimitationReason>,
    pub shortfall: Option<Shortfall>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub rtt_ms: Option<f64>,
    pub loss_percent: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub level: Option<Level>,
    pub connection: Option<Connection>,
    pub relay_protocol: Option<String>,
    pub streams: Vec<Stream>,
}

/// The server's weak-connection numbers (`features.voice_weak_network`)
#[derive(Clone, Copy, Debug)]
pub struct Thresholds {
    pub weak_loss_percent: f64,
    pub bad_loss_percent: f64,
    pub weak_rtt_ms: f64,
    pub bad_rtt_ms: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            weak_loss_percent: 5.,
            bad_loss_percent: 15.,
            weak_rtt_ms: 400.,
            bad_rtt_ms: 800.,
        }
    }
}

/// `rateSample`
pub fn rate(rtt_ms: Option<f64>, loss_percent: Option<f64>, t: &Thresholds) -> Level {
    let mut level = Level::Good;
    if let Some(loss) = loss_percent {
        if loss >= t.bad_loss_percent {
            level = Level::Bad;
        } else if loss >= t.weak_loss_percent {
            level = Level::Weak;
        }
    }
    if let Some(rtt) = rtt_ms {
        if rtt >= t.bad_rtt_ms {
            level = level.max(Level::Bad);
        } else if rtt >= t.weak_rtt_ms {
            level = level.max(Level::Weak);
        }
    }
    level
}

/// One statistics entry, the parts the panel reads
#[derive(Clone, Debug)]
enum Entry {
    Transport {
        pair: String,
    },
    Pair {
        local: String,
        remote: String,
        nominated: bool,
        succeeded: bool,
        rtt: f64,
    },
    Candidate {
        relay: bool,
        protocol: String,
        relay_protocol: Option<String>,
    },
    Inbound {
        ssrc: String,
        video: bool,
        codec: String,
        lost: i64,
        received: u64,
        jitter: f64,
        bytes: u64,
        w: u32,
        h: u32,
        fps: f64,
        track: String,
    },
    Outbound {
        ssrc: String,
        video: bool,
        codec: String,
        packets: u64,
        bytes: u64,
        w: u32,
        h: u32,
        fps: f64,
        limitation: QualityLimitationReason,
        source: String,
        active: bool,
    },
    RemoteInbound {
        ssrc: String,
        video: bool,
        lost: i64,
        jitter: f64,
        rtt: f64,
    },
    Codec {
        mime: String,
    },
    Source {
        track: String,
    },
}

/// One reading of both peer connections; ids made unique per connection
pub struct Snapshot {
    at: Instant,
    stats: HashMap<String, Entry>,
}

fn relay_name(p: IceServerTransportProtocol) -> String {
    match p {
        IceServerTransportProtocol::Udp => "UDP",
        IceServerTransportProtocol::Tcp => "TCP",
        IceServerTransportProtocol::Tls => "TLS",
    }
    .to_owned()
}

fn convert(pc: usize, s: RtcStats) -> Option<(String, Entry)> {
    let id = |raw: &str| {
        if raw.is_empty() {
            String::new()
        } else {
            format!("{pc}:{raw}")
        }
    };
    Some(match s {
        RtcStats::Transport(t) => (
            id(&t.rtc.id),
            Entry::Transport {
                pair: id(&t.transport.selected_candidate_pair_id),
            },
        ),
        RtcStats::CandidatePair(c) => (
            id(&c.rtc.id),
            Entry::Pair {
                local: id(&c.candidate_pair.local_candidate_id),
                remote: id(&c.candidate_pair.remote_candidate_id),
                nominated: c.candidate_pair.nominated,
                succeeded: c.candidate_pair.state == Some(IceCandidatePairState::Succeeded),
                rtt: c.candidate_pair.current_round_trip_time,
            },
        ),
        RtcStats::LocalCandidate(c) => (
            id(&c.rtc.id),
            Entry::Candidate {
                relay: c.local_candidate.candidate_type == Some(IceCandidateType::Relay),
                protocol: c.local_candidate.protocol.clone(),
                relay_protocol: c.local_candidate.relay_protocol.map(relay_name),
            },
        ),
        RtcStats::RemoteCandidate(c) => (
            id(&c.rtc.id),
            Entry::Candidate {
                relay: c.remote_candidate.candidate_type == Some(IceCandidateType::Relay),
                protocol: c.remote_candidate.protocol.clone(),
                relay_protocol: None,
            },
        ),
        RtcStats::InboundRtp(r) => (
            id(&r.rtc.id),
            Entry::Inbound {
                ssrc: format!("{pc}:{}", r.stream.ssrc),
                video: r.stream.kind == "video",
                codec: id(&r.stream.codec_id),
                lost: r.received.packets_lost,
                received: r.received.packets_received,
                jitter: r.received.jitter,
                bytes: r.inbound.bytes_received,
                w: r.inbound.frame_width,
                h: r.inbound.frame_height,
                fps: r.inbound.frames_per_second,
                track: r.inbound.track_identifier.clone(),
            },
        ),
        RtcStats::OutboundRtp(r) => (
            id(&r.rtc.id),
            Entry::Outbound {
                ssrc: format!("{pc}:{}", r.stream.ssrc),
                video: r.stream.kind == "video",
                codec: id(&r.stream.codec_id),
                packets: r.sent.packets_sent,
                bytes: r.sent.bytes_sent,
                w: r.outbound.frame_width,
                h: r.outbound.frame_height,
                fps: r.outbound.frames_per_second,
                limitation: r.outbound.quality_limitation_reason,
                source: id(&r.outbound.media_source_id),
                active: r.outbound.active,
            },
        ),
        RtcStats::RemoteInboundRtp(r) => (
            id(&r.rtc.id),
            Entry::RemoteInbound {
                ssrc: format!("{pc}:{}", r.stream.ssrc),
                video: r.stream.kind == "video",
                lost: r.received.packets_lost,
                jitter: r.received.jitter,
                rtt: r.remote_inbound.round_trip_time,
            },
        ),
        RtcStats::Codec(c) => (
            id(&c.rtc.id),
            Entry::Codec {
                mime: c.codec.mime_type.clone(),
            },
        ),
        RtcStats::MediaSource(m) => (
            id(&m.rtc.id),
            Entry::Source {
                track: m.source.track_identifier.clone(),
            },
        ),
        _ => return None,
    })
}

/// Read both peer connections of the call now
pub async fn snapshot(room: &Room) -> Option<Snapshot> {
    let at = Instant::now();
    let s = room.get_stats().await.ok()?;
    let mut stats = HashMap::new();
    for (pc, list) in [s.publisher_stats, s.subscriber_stats]
        .into_iter()
        .enumerate()
    {
        for entry in list {
            if let Some((id, e)) = convert(pc, entry) {
                stats.insert(id, e);
            }
        }
    }
    Some(Snapshot { at, stats })
}

fn source_of(s: TrackSource) -> Source {
    match s {
        TrackSource::Microphone => Source::Microphone,
        TrackSource::Camera => Source::Camera,
        TrackSource::Screenshare => Source::Screen,
        TrackSource::ScreenshareAudio => Source::ScreenAudio,
        _ => Source::Unknown,
    }
}

/// `trackLabels`: what each track is, by its WebRTC track id. `who` is the
/// participant's identity (the user id); `own_share`: the quality our
/// own screen is shared at.
pub fn labels(room: &Room, own_share: Option<Target>) -> HashMap<String, Label> {
    let mut out = HashMap::new();
    for publication in room.local_participant().track_publications().into_values() {
        let Some(track) = publication.track() else {
            continue;
        };
        let source = source_of(publication.source());
        let target = (source == Source::Screen).then_some(own_share).flatten();
        out.insert(
            track.rtc_track().id(),
            Label {
                source,
                who: None,
                target,
            },
        );
    }
    for p in room.remote_participants().into_values() {
        let who = p.identity().as_str().to_owned();
        for publication in p.track_publications().into_values() {
            let Some(track) = publication.track() else {
                continue;
            };
            let source = source_of(publication.source());
            let d = publication.dimension();
            let target = (source == Source::Screen && d.0 > 0 && d.1 > 0).then_some(Target {
                width: d.0,
                height: d.1,
                fps: None,
            });
            out.insert(
                track.rtc_track().id(),
                Label {
                    source,
                    who: Some(who.clone()),
                    target,
                },
            );
        }
    }
    out
}

/// Packets that have to move between two readings before loss counts
const MIN_PACKETS: i64 = 20;

/// `lossOf`: (lost before, lost now, moved before, moved now)
fn loss_of(pairs: impl Iterator<Item = (i64, i64, i64, i64)>) -> Option<f64> {
    let (mut lost, mut moved) = (0i64, 0i64);
    for (lb, ln, mb, mn) in pairs {
        if mn < mb || ln < lb {
            continue;
        }
        lost += ln - lb;
        moved += mn - mb;
    }
    if moved < MIN_PACKETS {
        return None;
    }
    Some((lost as f64 / moved.max(lost) as f64 * 100.).min(100.))
}

fn codec_name(mime: &str) -> Option<String> {
    let name = mime.split('/').nth(1)?;
    if name.is_empty() {
        return None;
    }
    Some(match name.to_lowercase().as_str() {
        "opus" => "Opus".to_owned(),
        "red" => "RED".to_owned(),
        _ => name.to_uppercase(),
    })
}

fn rate_of(before: Option<u64>, now: u64, seconds: f64) -> Option<f64> {
    let before = before?;
    if seconds <= 0. || now < before {
        return None;
    }
    Some((now - before) as f64 * 8. / seconds)
}

const SIZE_SLACK: f64 = 0.85;
const FPS_SLACK: f64 = 0.8;

/// `shareShortfall`
pub fn shortfall(s: &Stream) -> Option<Shortfall> {
    let target = s.label.target?;
    if s.label.source != Source::Screen {
        return None;
    }
    let (w, h) = (
        s.width.filter(|w| *w > 0)? as f64,
        s.height.filter(|h| *h > 0)? as f64,
    );
    let (long, short) = (w.max(h), w.min(h));
    let (tl, ts) = (
        target.width.max(target.height) as f64,
        target.width.min(target.height) as f64,
    );
    let smaller = (long / tl).max(short / ts) < SIZE_SLACK;
    let slower = matches!((target.fps, s.fps), (Some(t), Some(f)) if f < t * FPS_SLACK);
    if !smaller && !slower {
        return None;
    }
    if s.out {
        return match s.limitation {
            Some(QualityLimitationReason::Bandwidth) => Some(Shortfall::Upload),
            Some(QualityLimitationReason::Cpu) => Some(Shortfall::Cpu),
            _ if slower && !smaller => Some(Shortfall::Static),
            _ => None,
        };
    }
    Some(if smaller {
        Shortfall::Connection
    } else {
        Shortfall::Sender
    })
}

/// `summarize`: the details from a reading and the one before
pub fn summarize(
    before: Option<&Snapshot>,
    now: &Snapshot,
    labels: &HashMap<String, Label>,
    t: &Thresholds,
) -> Details {
    let stats = &now.stats;
    let seconds = before
        .map(|b| now.at.duration_since(b.at).as_secs_f64())
        .unwrap_or(0.);
    let old = |id: &str| before.and_then(|b| b.stats.get(id));

    // the candidate pairs in use
    let mut pairs: Vec<&Entry> = Vec::new();
    for e in stats.values() {
        if let Entry::Transport { pair } = e
            && let Some(p) = stats.get(pair)
            && !pairs.iter().any(|q| std::ptr::eq(*q, p))
        {
            pairs.push(p);
        }
    }
    if pairs.is_empty() {
        pairs = stats
            .values()
            .filter(|e| {
                matches!(
                    e,
                    Entry::Pair {
                        nominated: true,
                        succeeded: true,
                        ..
                    }
                )
            })
            .collect();
    }
    // round trip time: the slowest connection in use
    let mut rtt_ms: Option<f64> = None;
    for p in &pairs {
        if let Entry::Pair { rtt, .. } = p
            && *rtt > 0.
        {
            rtt_ms = Some(rtt_ms.unwrap_or(0.).max(rtt * 1000.));
        }
    }
    if rtt_ms.is_none() {
        for e in stats.values() {
            if let Entry::RemoteInbound { rtt, .. } = e
                && *rtt > 0.
            {
                rtt_ms = Some(rtt_ms.unwrap_or(0.).max(rtt * 1000.));
            }
        }
    }

    // loss, as the weak-connection watch counts it
    let loss_percent = before.and_then(|b| {
        let down = loss_of(stats.values().filter_map(|e| match e {
            Entry::Inbound {
                ssrc,
                lost,
                received,
                ..
            } => b.stats.values().find_map(|o| match o {
                Entry::Inbound {
                    ssrc: s2,
                    lost: ol,
                    received: or,
                    ..
                } if s2 == ssrc => Some((*ol, *lost, *or as i64 + *ol, *received as i64 + *lost)),
                _ => None,
            }),
            _ => None,
        }));
        let sent = |snap: &Snapshot, ssrc: &str| {
            snap.stats.values().find_map(|o| match o {
                Entry::Outbound {
                    ssrc: s2, packets, ..
                } if s2 == ssrc => Some(*packets as i64),
                _ => None,
            })
        };
        let up = loss_of(stats.values().filter_map(|e| match e {
            Entry::RemoteInbound { ssrc, lost, .. } => {
                let old_lost = b.stats.values().find_map(|o| match o {
                    Entry::RemoteInbound {
                        ssrc: s2, lost: ol, ..
                    } if s2 == ssrc => Some(*ol),
                    _ => None,
                })?;
                Some((old_lost, *lost, sent(b, ssrc)?, sent(now, ssrc)?))
            }
            _ => None,
        }));
        if down.is_some() || up.is_some() {
            Some(down.unwrap_or(0.).max(up.unwrap_or(0.)))
        } else {
            Some(0.)
        }
    });
    let level = (rtt_ms.is_some() || loss_percent.is_some()).then(|| rate(rtt_ms, loss_percent, t));

    let codec_of = |id: &str| match stats.get(id) {
        Some(Entry::Codec { mime }) => codec_name(mime),
        _ => None,
    };
    let unknown = Label {
        source: Source::Unknown,
        who: None,
        target: None,
    };

    let mut streams = Vec::new();
    let (mut jitter_in, mut jitter_up): (Option<f64>, Option<f64>) = (None, None);
    let mut out_by_source: Vec<(String, Stream, i64)> = Vec::new();
    for (id, e) in stats {
        match e {
            Entry::Inbound {
                video,
                codec,
                jitter,
                bytes,
                w,
                h,
                fps,
                track,
                ..
            } => {
                if !video {
                    jitter_in = Some(jitter_in.unwrap_or(0.).max(jitter * 1000.));
                }
                let bitrate = rate_of(
                    match old(id) {
                        Some(Entry::Inbound { bytes, .. }) => Some(*bytes),
                        _ => None,
                    },
                    *bytes,
                    seconds,
                );
                streams.push(Stream {
                    kind: if *video { Kind::Video } else { Kind::Audio },
                    out: false,
                    label: labels
                        .get(track)
                        .cloned()
                        .unwrap_or_else(|| unknown.clone()),
                    bitrate,
                    codec: codec_of(codec),
                    width: (*w > 0).then_some(*w),
                    height: (*h > 0).then_some(*h),
                    fps: (*video && *fps > 0.).then_some(*fps),
                    limitation: None,
                    shortfall: None,
                });
            }
            Entry::Outbound {
                video,
                codec,
                bytes,
                w,
                h,
                fps,
                limitation,
                source,
                active,
                ..
            } => {
                let bitrate = rate_of(
                    match old(id) {
                        Some(Entry::Outbound { bytes, .. }) => Some(*bytes),
                        _ => None,
                    },
                    *bytes,
                    seconds,
                );
                let track = match stats.get(source) {
                    Some(Entry::Source { track }) => track.clone(),
                    _ => String::new(),
                };
                let key = if source.is_empty() {
                    id.clone()
                } else {
                    source.clone()
                };
                let (width, height) = if *active {
                    ((*w > 0).then_some(*w), (*h > 0).then_some(*h))
                } else {
                    (None, None)
                };
                let area = width.unwrap_or(0) as i64 * height.unwrap_or(0) as i64;
                let at = match out_by_source.iter().position(|(k, ..)| *k == key) {
                    Some(i) => i,
                    None => {
                        out_by_source.push((
                            key,
                            Stream {
                                kind: if *video { Kind::Video } else { Kind::Audio },
                                out: true,
                                label: labels
                                    .get(&track)
                                    .cloned()
                                    .unwrap_or_else(|| unknown.clone()),
                                bitrate: None,
                                codec: None,
                                width: None,
                                height: None,
                                fps: None,
                                limitation: None,
                                shortfall: None,
                            },
                            -1,
                        ));
                        out_by_source.len() - 1
                    }
                };
                let (_, stream, best) = &mut out_by_source[at];
                if let Some(b) = bitrate {
                    stream.bitrate = Some(stream.bitrate.unwrap_or(0.) + b);
                }
                if stream.codec.is_none() {
                    stream.codec = codec_of(codec);
                }
                // the largest layer that is sent is what others can see at best
                if area > *best {
                    *best = area;
                    stream.width = width;
                    stream.height = height;
                    stream.fps = (*video && *fps > 0.).then_some(*fps);
                    stream.limitation =
                        (*limitation != QualityLimitationReason::None).then_some(*limitation);
                }
            }
            Entry::RemoteInbound {
                video: false,
                jitter,
                ..
            } => {
                jitter_up = Some(jitter_up.unwrap_or(0.).max(jitter * 1000.));
            }
            _ => {}
        }
    }
    streams.extend(out_by_source.into_iter().map(|(_, s, _)| s));
    for s in &mut streams {
        s.shortfall = shortfall(s);
    }

    // UDP, TCP, or relayed through TURN
    let (mut connection, mut relay_protocol) = (None, None);
    if let Some(Entry::Pair { local, remote, .. }) = pairs.first() {
        let cand = |id: &str| match stats.get(id) {
            Some(Entry::Candidate {
                relay,
                protocol,
                relay_protocol,
            }) => Some((*relay, protocol.clone(), relay_protocol.clone())),
            _ => None,
        };
        let (l, r) = (cand(local), cand(remote));
        if l.as_ref().is_some_and(|c| c.0) || r.as_ref().is_some_and(|c| c.0) {
            connection = Some(Connection::Relay);
            relay_protocol = l.and_then(|c| {
                c.2.or_else(|| (!c.1.is_empty()).then(|| c.1.to_uppercase()))
            });
        } else {
            let protocol = l
                .map(|c| c.1)
                .filter(|p| !p.is_empty())
                .or_else(|| r.map(|c| c.1))
                .unwrap_or_default()
                .to_lowercase();
            connection = match protocol.as_str() {
                "tcp" => Some(Connection::Tcp),
                "udp" => Some(Connection::Udp),
                _ => None,
            };
        }
    }

    Details {
        rtt_ms,
        loss_percent,
        jitter_ms: jitter_in.or(jitter_up),
        level,
        connection,
        relay_protocol,
        streams,
    }
}

/// Readings the ping shown is the average of
pub const PING_AVERAGE_OF: usize = 5;

/// `withAveragePing`: the ping over the last few readings, and the verdict
/// from that
pub fn with_average_ping(mut d: Details, recent: &[f64], t: &Thresholds) -> Details {
    let Some(rtt) = d.rtt_ms else { return d };
    let mut window: Vec<f64> = recent.to_vec();
    window.push(rtt);
    let start = window.len().saturating_sub(PING_AVERAGE_OF);
    let window = &window[start..];
    let avg = window.iter().sum::<f64>() / window.len() as f64;
    d.rtt_ms = Some(avg);
    d.level = Some(rate(Some(avg), d.loss_percent, t));
    d
}

/// "1:05" or "1:02:05"
pub fn format_duration(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Bitrate in kbps under a megabit, Mbps above
pub fn format_bitrate(bps: Option<f64>) -> Option<String> {
    let bps = bps?;
    Some(if bps >= 1_000_000. {
        format!("{:.1} Mbps", bps / 1_000_000.)
    } else {
        format!("{} kbps", (bps / 1000.).round() as i64)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(format_duration(65), "1:05");
        assert_eq!(format_duration(3725), "1:02:05");
        assert_eq!(format_bitrate(Some(64_000.)).unwrap(), "64 kbps");
        assert_eq!(format_bitrate(Some(1_200_000.)).unwrap(), "1.2 Mbps");
        assert_eq!(codec_name("audio/opus").unwrap(), "Opus");
        assert_eq!(codec_name("video/VP8").unwrap(), "VP8");
    }

    #[test]
    fn rates() {
        let t = Thresholds::default();
        assert_eq!(rate(Some(30.), Some(0.), &t), Level::Good);
        assert_eq!(rate(Some(450.), Some(0.), &t), Level::Weak);
        assert_eq!(rate(Some(30.), Some(20.), &t), Level::Bad);
        assert_eq!(loss_of([(0, 5, 0, 100)].into_iter()), Some(5.));
        assert_eq!(loss_of([(0, 1, 0, 10)].into_iter()), None);
    }
}
