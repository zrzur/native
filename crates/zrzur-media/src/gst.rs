//! Linux: the player session on GStreamer (`playbin`), the same contract as
//! Media Foundation's (`player.rs`): frames BGRA at the display size, one
//! held at a time; paused, the thread sleeps; 30 s paused (or a poster
//! done) the pipeline goes and is opened again at the same place.
//!
//! - The picture: `videoconvert ! videoscale ! capsfilter(BGRA, W x H) !
//!   appsink` as playbin's video sink; the size follows `set_display_size`
//!   (caps changed in place). The appsink syncs on the pipeline clock, so a
//!   sample is pulled when it is due and published as it is.
//! - The sound: playbin's own audio sink (PipeWire / PulseAudio / ALSA),
//!   its `volume` / `mute` from the engine's; the speakers chosen in Voice
//!   & Video through `alsasink device=<their ALSA PCM>` (the voice engine
//!   lists and opens them through ALSA too), taken when the file is opened.
//! - A URL plays from the shared download (`stream.rs`) through `appsrc`
//!   (random access, progressive), so the temp folder, its cap and the
//!   poster's small fetch are the same as on Windows.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as gst_app;
use gstreamer_video as gst_video;

use crate::drive::{self, Exit, SUSPEND_AFTER};
use crate::stream::Download;
use crate::{Frame, Kind, Shared, State};

pub fn run(shared: &Arc<Shared>) {
    if let Err(e) = gst::init() {
        log::info!("media: GStreamer did not start ({e})");
        shared.set_state(State::Failed);
        return;
    }
    prefer_system_memory_decoders();
    drive::drive(shared, |shared, temp| {
        let poster = match drive::begin(shared, temp) {
            Ok(p) => p,
            Err(e) => return e,
        };
        match Session::open(shared, temp.as_ref(), poster) {
            Ok(mut s) => {
                let exit = s.run();
                s.close();
                exit
            }
            Err(e) => Exit::Failed(format!("{e:#}")),
        }
    });
}

/// NVIDIA's CUDA decoders hand out CUDA memory the BGRA sink cannot take:
/// each open then pays for CUDA's start and a renegotiation (measured in
/// WSL: first picture 2.0-2.7 s with them, 0.5-1.4 s without). They are
/// put below the software decoders once; VA-API decoders (system memory
/// out) keep their place. `ZRZUR_MEDIA_GST_CUDA=1` keeps them first.
fn prefer_system_memory_decoders() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("ZRZUR_MEDIA_GST_CUDA").is_some() {
            return;
        }
        let registry = gst::Registry::get();
        for name in [
            "nvh264dec",
            "nvh265dec",
            "nvvp8dec",
            "nvvp9dec",
            "nvav1dec",
            "nvmpegvideodec",
            "nvmpeg2videodec",
            "nvmpeg4videodec",
            "nvjpegdec",
        ] {
            if let Some(f) = registry.lookup_feature(name) {
                f.set_rank(gst::Rank::MARGINAL);
            }
        }
    });
}

fn bgra_caps(size: Option<(u32, u32)>) -> gst::Caps {
    let mut b = gst_video::VideoCapsBuilder::new().format(gst_video::VideoFormat::Bgra);
    if let Some((w, h)) = size {
        b = b
            .width(w as i32)
            .height(h as i32)
            .pixel_aspect_ratio(gst::Fraction::new(1, 1));
    }
    b.build()
}

fn secs(t: gst::ClockTime) -> f64 {
    t.nseconds() as f64 / 1e9
}

struct Session {
    shared: Arc<Shared>,
    playbin: gst::Element,
    sink: Option<gst_app::AppSink>,
    filter: Option<gst::Element>,
    /// set before the pipeline goes: a read waiting for bytes gives up
    stop: Arc<AtomicBool>,
    dl: Option<Arc<crate::stream::Inner>>,
    poster: bool,
    playing: bool,
    ended: bool,
    visible: bool,
    out: Option<(u32, u32)>,
    volume: (f32, bool),
    last_pos: Instant,
}

impl Session {
    fn open(shared: &Arc<Shared>, dl: Option<&Download>, poster: bool) -> anyhow::Result<Session> {
        let playbin = gst::ElementFactory::make("playbin").build()?;
        let video = shared.kind == Kind::Video;
        // no subtitles; volume in software (one stream, no system mixer)
        playbin.set_property_from_str(
            "flags",
            if video {
                "audio+video+soft-volume"
            } else {
                "audio+soft-volume"
            },
        );
        let stop = Arc::new(AtomicBool::new(false));
        match dl {
            Some(d) => {
                playbin.set_property("uri", "appsrc://");
                let inner = d.inner.clone();
                let stop2 = stop.clone();
                playbin.connect("source-setup", false, move |args| {
                    if let Some(src) = args.get(1).and_then(|v| v.get::<gst::Element>().ok())
                        && let Ok(appsrc) = src.downcast::<gst_app::AppSrc>()
                    {
                        feed(&appsrc, inner.clone(), stop2.clone());
                    }
                    None
                });
            }
            None => {
                let uri = gst::glib::filename_to_uri(&shared.src, None)?;
                playbin.set_property("uri", uri.as_str());
            }
        }
        let (sink, filter) = if video {
            let convert = gst::ElementFactory::make("videoconvert").build()?;
            let scale = gst::ElementFactory::make("videoscale").build()?;
            let filter = gst::ElementFactory::make("capsfilter")
                .property("caps", bgra_caps(None))
                .build()?;
            let sink = gst_app::AppSink::builder()
                .sync(true)
                .max_buffers(1)
                .drop(true)
                .build();
            let bin = gst::Bin::new();
            bin.add_many([&convert, &scale, &filter, sink.upcast_ref()])?;
            gst::Element::link_many([&convert, &scale, &filter, sink.upcast_ref()])?;
            let pad = convert
                .static_pad("sink")
                .ok_or_else(|| anyhow::anyhow!("videoconvert has no sink pad"))?;
            bin.add_pad(&gst::GhostPad::with_target(&pad)?)?;
            playbin.set_property("video-sink", &bin);
            (Some(sink), Some(filter))
        } else {
            (None, None)
        };
        if poster {
            // a poster makes no sound: no audio device opened for it
            let fake = gst::ElementFactory::make("fakesink").build()?;
            playbin.set_property("audio-sink", &fake);
        } else if let Some(pcm) = {
            let name = shared.ctl.lock().device.clone();
            let id = crate::output::device_id(&name);
            if !name.is_empty() {
                log::debug!("media: speakers {name:?} -> ALSA {id:?}");
            }
            id
        } {
            // the speakers chosen in Voice & Video (listed through ALSA, as
            // the voice engine opens them): the same PCM through alsasink
            match gst::ElementFactory::make("alsasink")
                .property("device", pcm.as_str())
                .build()
            {
                Ok(sink) => playbin.set_property("audio-sink", &sink),
                Err(e) => log::info!("media: no alsasink ({e}); the default speakers play"),
            }
        }
        let visible = shared.ctl.lock().visible;
        Ok(Session {
            shared: shared.clone(),
            playbin,
            sink,
            filter,
            stop,
            dl: dl.map(|d| d.inner.clone()),
            poster,
            playing: false,
            ended: false,
            visible,
            out: None,
            volume: (-1.0, false),
            last_pos: Instant::now(),
        })
    }

    fn close(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.playbin.set_state(gst::State::Null);
    }

    /// Wait for the pipeline to settle (preroll after open or a flushing
    /// seek); quit or an error end it
    fn settle(&self) -> Result<(), Exit> {
        let bus = self
            .playbin
            .bus()
            .ok_or_else(|| Exit::Failed("no bus".into()))?;
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            if self.shared.ctl.lock().quit {
                return Err(Exit::Quit);
            }
            if Instant::now() > until {
                return Err(Exit::Failed("the file did not open in time".into()));
            }
            let Some(msg) = bus.timed_pop_filtered(
                gst::ClockTime::from_mseconds(100),
                &[
                    gst::MessageType::AsyncDone,
                    gst::MessageType::Error,
                    gst::MessageType::Eos,
                ],
            ) else {
                continue;
            };
            match msg.view() {
                gst::MessageView::Error(e) => {
                    return Err(Exit::Failed(format!("{} ({:?})", e.error(), e.debug())));
                }
                _ => return Ok(()),
            }
        }
    }

    /// The pulled picture as the engine's newest frame
    fn publish(&self, sample: &gst::Sample) {
        let (Some(buffer), Some(caps)) = (sample.buffer(), sample.caps()) else {
            return;
        };
        let Ok(info) = gst_video::VideoInfo::from_caps(caps) else {
            return;
        };
        let Ok(map) = buffer.map_readable() else {
            return;
        };
        let (w, h) = (info.width() as usize, info.height() as usize);
        let stride = info.stride()[0] as usize;
        let row = w * 4;
        if stride < row || map.len() < stride * (h.saturating_sub(1)) + row {
            return;
        }
        let mut bgra = Vec::with_capacity(row * h);
        for y in 0..h {
            bgra.extend_from_slice(&map[y * stride..y * stride + row]);
        }
        // opaque, as on Windows
        for px in bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }
        *self.shared.frame.lock() = Some(Frame {
            width: w as u32,
            height: h as u32,
            bgra,
        });
        self.shared.bump();
    }

    /// The size frames come out at, from the picture's and the display's
    fn resize(&mut self, natural: (u32, u32)) {
        let display = self.shared.ctl.lock().display;
        let out = drive::fit(natural, display);
        if self.out != Some(out)
            && let Some(f) = &self.filter
        {
            f.set_property("caps", bgra_caps(Some(out)));
            self.out = Some(out);
        }
    }

    fn seek(&mut self, to: f64) -> Result<(), Exit> {
        let t = gst::ClockTime::from_nseconds((to.max(0.0) * 1e9) as u64);
        if self
            .playbin
            .seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, t)
            .is_err()
        {
            log::debug!("media: seek to {to:.2} refused");
            return Ok(());
        }
        self.ended = false;
        self.shared.set_position(to);
        if !self.playing {
            // paused: the new place's picture (preroll)
            self.settle()?;
            if self.visible
                && let Some(s) = self
                    .sink
                    .as_ref()
                    .and_then(|s| s.try_pull_preroll(gst::ClockTime::ZERO))
            {
                self.publish(&s);
            }
        }
        Ok(())
    }

    fn position(&self) -> f64 {
        self.playbin
            .query_position::<gst::ClockTime>()
            .map(secs)
            .unwrap_or_else(|| self.shared.position())
    }

    fn sync_volume(&mut self) {
        let q = &self.shared.queue;
        let v = (
            f32::from_bits(q.volume.load(Ordering::Relaxed)),
            q.muted.load(Ordering::Relaxed),
        );
        if v != self.volume {
            self.playbin.set_property("volume", v.0 as f64);
            self.playbin.set_property("mute", v.1);
            self.volume = v;
        }
    }

    fn run(&mut self) -> Exit {
        self.sync_volume();
        // open: preroll paused, at the picture's own size first
        if self.playbin.set_state(gst::State::Paused).is_err() {
            return Exit::Failed("the file could not be opened".into());
        }
        if let Err(e) = self.settle() {
            return e;
        }
        if let Some(d) = self.playbin.query_duration::<gst::ClockTime>() {
            self.shared.set_duration(secs(d));
        }
        let natural = self.sink.as_ref().and_then(|s| {
            let sample = s.try_pull_preroll(gst::ClockTime::ZERO)?;
            let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
            Some((info.width(), info.height()))
        });
        *self.shared.natural.lock() = natural;
        self.shared
            .has_video
            .store(natural.is_some(), Ordering::Relaxed);
        log::info!(
            "media: opened (video {:?}, {:.1} s, GStreamer)",
            natural,
            self.shared.duration()
        );
        self.shared.suspended.store(false, Ordering::Relaxed);
        // the display size, and the place to start (a resume, a seek
        // before play): one flushing seek prerolls the first picture there
        if let Some(n) = natural {
            self.resize(n);
        }
        let start = self.shared.ctl.lock().seek.take().unwrap_or(0.0);
        if let Err(e) = self.seek(start) {
            return e;
        }
        if self.poster {
            // first picture and duration: done, let go
            let poster_only = {
                let c = self.shared.ctl.lock();
                c.poster && !c.play
            };
            if poster_only {
                if let Some(d) = &self.dl {
                    self.shared.set_buffered(d.buffered());
                }
                self.shared.set_state(State::Paused);
                return Exit::Suspend(start);
            }
        }
        let bus = match self.playbin.bus() {
            Some(b) => b,
            None => return Exit::Failed("no bus".into()),
        };
        let mut idle_since = Instant::now();
        loop {
            // what the UI asked
            let (quit, play, seek, display_changed, visible, evict, speakers) = {
                let mut c = self.shared.ctl.lock();
                let d = std::mem::take(&mut c.display_changed);
                c.visible_changed = false;
                let s = std::mem::take(&mut c.device_changed);
                (c.quit, c.play, c.seek.take(), d, c.visible, c.evict, s)
            };
            if quit {
                return Exit::Quit;
            }
            // other speakers chosen: the audio sink is made at open, so
            // open again here (a play opens at once, at the same place)
            if speakers && !self.poster {
                let at = seek.unwrap_or_else(|| self.shared.position());
                return Exit::Suspend(at);
            }
            self.visible = visible;
            if let Some(to) = seek
                && let Err(e) = self.seek(to)
            {
                return e;
            }
            if display_changed && let Some(n) = natural {
                self.resize(n);
                if !self.playing {
                    let at = self.position();
                    if let Err(e) = self.seek(at) {
                        return e;
                    }
                }
            }
            let go = play && !self.ended;
            if go != self.playing {
                let to = if go {
                    gst::State::Playing
                } else {
                    gst::State::Paused
                };
                if self.playbin.set_state(to).is_err() {
                    return Exit::Failed("the player did not change state".into());
                }
                self.playing = go;
                idle_since = Instant::now();
            }
            self.sync_volume();
            self.shared.set_state(if self.ended {
                State::Ended
            } else if go {
                State::Playing
            } else {
                State::Paused
            });
            if let Some(d) = &self.dl {
                self.shared.set_buffered(d.buffered());
            }
            // the bus: the end, errors
            while let Some(msg) = bus.pop() {
                match msg.view() {
                    gst::MessageView::Eos(_) => {
                        self.ended = true;
                        let d = self.shared.duration();
                        self.shared.set_position(d);
                        self.shared.set_state(State::Ended);
                    }
                    gst::MessageView::Error(e) => {
                        return Exit::Failed(format!("{} ({:?})", e.error(), e.debug()));
                    }
                    _ => {}
                }
            }
            if go {
                // the next due picture (the sink waits for its time); a
                // file with no picture leaves the sink unlinked, where a
                // pull returns at once: sleep instead
                match self.sink.as_ref().filter(|_| natural.is_some()) {
                    Some(sink) => {
                        if let Some(s) = sink.try_pull_sample(gst::ClockTime::from_mseconds(15))
                            && self.visible
                        {
                            self.publish(&s);
                        }
                    }
                    None => std::thread::sleep(Duration::from_millis(50)),
                }
                if self.last_pos.elapsed() > Duration::from_millis(40) {
                    self.shared.set_position(self.position());
                    self.last_pos = Instant::now();
                }
                continue;
            }
            // paused or ended: sleep until asked; long enough, let go
            if evict || idle_since.elapsed() >= SUSPEND_AFTER {
                return Exit::Suspend(self.position());
            }
            let mut c = self.shared.ctl.lock();
            if !c.quit && !c.play && c.seek.is_none() && !c.display_changed && !c.evict {
                let left = SUSPEND_AFTER.saturating_sub(idle_since.elapsed());
                self.shared
                    .cv
                    .wait_for(&mut c, left.max(Duration::from_millis(10)));
            }
        }
    }
}

/// `appsrc` reading the download at the place GStreamer asks for (random
/// access: demuxers seek, an mp4's index may be at its end)
fn feed(appsrc: &gst_app::AppSrc, inner: Arc<crate::stream::Inner>, stop: Arc<AtomicBool>) {
    let len = inner.len().unwrap_or(0);
    appsrc.set_stream_type(gst_app::AppStreamType::RandomAccess);
    appsrc.set_size(len as i64);
    let at = Arc::new(AtomicU64::new(0));
    let at2 = at.clone();
    appsrc.set_callbacks(
        gst_app::AppSrcCallbacks::builder()
            .need_data(move |src, length| {
                let want = (length as usize).clamp(4096, 1 << 20);
                let pos = at.load(Ordering::Relaxed);
                let mut buf = vec![0u8; want];
                match inner.read_at(pos, &mut buf, &stop) {
                    Ok(0) => {
                        let _ = src.end_of_stream();
                    }
                    Ok(n) => {
                        buf.truncate(n);
                        let mut b = gst::Buffer::from_mut_slice(buf);
                        if let Some(b) = b.get_mut() {
                            b.set_offset(pos);
                            b.set_offset_end(pos + n as u64);
                        }
                        at.store(pos + n as u64, Ordering::Relaxed);
                        let _ = src.push_buffer(b);
                    }
                    Err(_) => {
                        // closed, or the download failed: the pipeline ends
                        let _ = src.end_of_stream();
                    }
                }
            })
            .seek_data(move |_, offset| {
                at2.store(offset, Ordering::Relaxed);
                true
            })
            .build(),
    );
}

/// Decode only (no clock, no speakers): the sound of the file at `path` as
/// mono float samples at 48 kHz, at most `max` of them (voice messages'
/// waveforms, `wave.rs`).
pub(crate) fn read_mono(path: &std::path::Path, max: usize) -> anyhow::Result<Vec<f32>> {
    gst::init()?;
    let pipeline = gst::Pipeline::new();
    let src = gst::ElementFactory::make("filesrc")
        .property("location", path.to_string_lossy().as_ref())
        .build()?;
    let decode = gst::ElementFactory::make("decodebin").build()?;
    let convert = gst::ElementFactory::make("audioconvert").build()?;
    let resample = gst::ElementFactory::make("audioresample").build()?;
    let sink = gst_app::AppSink::builder()
        .caps(
            &gst::Caps::builder("audio/x-raw")
                .field("format", "F32LE")
                .field("layout", "interleaved")
                .field("channels", 1i32)
                .field("rate", 48_000i32)
                .build(),
        )
        .sync(false)
        .build();
    pipeline.add_many([&src, &decode, &convert, &resample, sink.upcast_ref()])?;
    src.link(&decode)?;
    gst::Element::link_many([&convert, &resample, sink.upcast_ref()])?;
    let convert_weak = convert.downgrade();
    decode.connect_pad_added(move |_, pad| {
        let is_audio = pad
            .current_caps()
            .and_then(|c| c.structure(0).map(|s| s.name().starts_with("audio/")))
            .unwrap_or(false);
        if let Some(convert) = convert_weak.upgrade()
            && is_audio
            && let Some(sinkpad) = convert.static_pad("sink")
            && !sinkpad.is_linked()
        {
            let _ = pad.link(&sinkpad);
        }
    });
    pipeline.set_state(gst::State::Playing)?;
    let bus = pipeline.bus().ok_or_else(|| anyhow::anyhow!("no bus"))?;
    let mut out: Vec<f32> = Vec::new();
    let result = loop {
        if let Some(s) = sink.try_pull_sample(gst::ClockTime::from_mseconds(100)) {
            if let Some(b) = s.buffer()
                && let Ok(m) = b.map_readable()
            {
                out.extend(
                    m.chunks_exact(4)
                        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])),
                );
            }
            if out.len() >= max {
                out.truncate(max);
                break Ok(());
            }
            continue;
        }
        if sink.is_eos() {
            break Ok(());
        }
        if let Some(msg) = bus.pop_filtered(&[gst::MessageType::Error]) {
            if let gst::MessageView::Error(e) = msg.view() {
                break Err(anyhow::anyhow!("{}", e.error()));
            }
        }
    };
    let _ = pipeline.set_state(gst::State::Null);
    result.map(|()| out)
}
