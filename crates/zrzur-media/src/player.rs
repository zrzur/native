//! The player thread: fetch, open, then read the file in order, queueing
//! the sound and showing each picture when the sound's clock reaches it.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::mf::{self, Read, Reader, Src};
use crate::output::{Fit, Output};
use crate::stream::{self, Download};
use crate::{Frame, Kind, Shared, State};

/// Sound queued ahead of the speakers while playing
const AHEAD_SECS: f64 = 1.0;
/// A picture this late is skipped
const LATE_SECS: f64 = 0.12;

enum Exit {
    Quit,
    Failed(String),
    /// paused long enough: decoders, the graphics device and the speaker
    /// stream are let go (RAM back); play or seek opens again here
    Suspend(f64),
}

/// Paused this long, a player lets go of what it holds
const SUSPEND_AFTER: Duration = Duration::from_secs(30);

pub fn run(shared: &Arc<Shared>) {
    // a URL's download stays for the player's life (a suspend keeps it)
    let mut temp: Option<Download> = None;
    loop {
        // wait for a load (first play / preload, or "Try again")
        {
            let mut c = shared.ctl.lock();
            while !c.load && !c.quit {
                shared.cv.wait(&mut c);
            }
            if c.quit {
                return;
            }
        }
        match load_and_play(shared, &mut temp) {
            Exit::Quit => return,
            Exit::Suspend(at) => {
                log::debug!("media: suspended at {at:.2}");
                let mut c = shared.ctl.lock();
                if c.seek.is_none() {
                    c.seek = Some(at);
                }
                // a play that came in meanwhile opens again at once
                c.load = c.play;
                shared.suspended.store(true, Ordering::Relaxed);
            }
            Exit::Failed(why) => {
                log::info!("media: could not play: {why}");
                // "Try again" fetches again
                temp = None;
                shared.suspended.store(false, Ordering::Relaxed);
                *shared.frame.lock() = None;
                let mut c = shared.ctl.lock();
                c.load = false;
                c.play = false;
                c.seek = None;
                drop(c);
                shared.set_state(State::Failed);
            }
        }
    }
}

fn load_and_play(shared: &Arc<Shared>, temp: &mut Option<Download>) -> Exit {
    // a poster: the first picture and the duration only, then let go
    let poster = shared.ctl.lock().poster;
    if !shared.suspended.load(Ordering::Relaxed) {
        shared.set_state(State::Loading);
    }
    let src = shared.src.clone();
    let remote = src.starts_with("http://") || src.starts_with("https://");
    if remote && temp.is_none() {
        // progressive: the readers start on the first bytes
        match Download::start(&src) {
            Ok(d) => *temp = Some(d),
            Err(e) => {
                if shared.ctl.lock().quit {
                    return Exit::Quit;
                }
                return Exit::Failed(format!("{e:#}"));
            }
        }
    }
    if let Some(d) = temp.as_ref() {
        d.inner.set_ahead(if poster {
            stream::POSTER_AHEAD
        } else {
            stream::AHEAD
        });
        shared.set_buffered(d.inner.buffered());
    } else {
        shared.set_buffered(1.0);
    }
    log::debug!("media: source ready");
    // a download Media Foundation will not read as it arrives (an Ogg
    // file: its reader wants a file) is opened as a file once complete
    let whole = temp.as_ref().and_then(|d| d.inner.whole_path());
    let mut source = match (temp.as_ref(), whole.as_deref()) {
        (_, Some(p)) => Src::Path(p),
        (Some(d), None) => Src::Stream(d),
        (None, None) => Src::Path(&src),
    };
    let whole_path: String;
    let _session = match mf::Session::new() {
        Ok(s) => s,
        Err(e) => return Exit::Failed(format!("{e:#}")),
    };
    let (device, display) = {
        let c = shared.ctl.lock();
        (c.device.clone(), c.display)
    };
    let mut out = match if poster {
        Err(anyhow::anyhow!("poster"))
    } else {
        Output::open(&device, shared.queue.clone())
    } {
        Ok(o) => Some(o),
        Err(_) if poster => None,
        Err(e) => {
            log::info!("media: no speakers ({e:#}); the picture plays without sound");
            None
        }
    };
    let speakers = out
        .as_ref()
        .map(|o| (o.rate, o.channels))
        .unwrap_or((48_000, 2));
    let video = shared.kind == Kind::Video;
    // the sound (and what the file holds) on one reader ...
    let ar = match Reader::open_src(&source, false, !poster, false, speakers, display) {
        Ok(r) => r,
        Err(e) => {
            let Src::Stream(d) = source else {
                return Exit::Failed(format!("{e:#}"));
            };
            log::debug!("media: not readable while it arrives ({e:#}); the whole file first");
            let cancelled = || shared.ctl.lock().quit;
            whole_path = match d.inner.complete(&cancelled) {
                Ok(p) => p,
                Err(e) => {
                    return if cancelled() {
                        Exit::Quit
                    } else {
                        Exit::Failed(format!("{e:#}"))
                    };
                }
            };
            shared.set_buffered(1.0);
            source = Src::Path(&whole_path);
            match Reader::open_src(&source, false, !poster, false, speakers, display) {
                Ok(r) => r,
                Err(e) => return Exit::Failed(format!("{e:#}")),
            }
        }
    };
    log::debug!("media: sound reader open");
    // ... the picture on another, on the graphics card when there is one
    let vr = if video && ar.has_video() {
        // ZRZUR_MEDIA_SOFTWARE=1: never the graphics card (to compare, or a driver that misbehaves)
        // (a poster is one picture: software, no graphics device made)
        let hardware = !poster && std::env::var_os("ZRZUR_MEDIA_SOFTWARE").is_none();
        let r = Reader::open_src(&source, true, false, hardware, speakers, display).or_else(|e| {
            log::info!("media: hardware open failed ({e:#}), trying software");
            Reader::open_src(&source, true, false, false, speakers, display)
        });
        match r {
            Ok(r) => Some(r),
            Err(e) => return Exit::Failed(format!("{e:#}")),
        }
    } else {
        None
    };
    log::info!(
        "media: opened (video {:?} -> {:?}, audio {:?}, {:.1} s, hardware {})",
        ar.natural,
        vr.as_ref().map(|r| r.out),
        ar.audio_format,
        ar.duration,
        vr.as_ref().is_some_and(|r| r.hardware)
    );
    let duration = ar
        .duration
        .max(vr.as_ref().map(|r| r.duration).unwrap_or(0.0));
    shared.set_duration(duration);
    *shared.natural.lock() = ar.natural;
    shared.has_video.store(vr.is_some(), Ordering::Relaxed);
    let from = ar.audio_format.unwrap_or(speakers);
    let ar = if ar.has_audio() && out.is_some() && !poster {
        Some(ar)
    } else {
        None
    };
    if ar.is_none() {
        out = None;
    }
    shared.suspended.store(false, Ordering::Relaxed);
    let visible = shared.ctl.lock().visible;
    let mut p = Play {
        shared: shared.clone(),
        dl: temp.as_ref().map(|d| d.inner.clone()),
        show_one: vr.is_some(),
        vr,
        ar,
        out,
        fit: Fit::new(from, speakers),
        speakers,
        duration,
        base: 0.0,
        need_base: true,
        wall_from: None,
        wall_acc: 0.0,
        pending: None,
        visible,
        video_from: 0.0,
        audio_end: 0.0,
        ended: false,
        playing: false,
        scratch: Vec::new(),
        last_pos: Instant::now(),
        shown: 0,
        skipped: 0,
        last_report: Instant::now(),
    };
    p.run()
}

type Sample = windows::Win32::Media::MediaFoundation::IMFSample;

struct Play {
    shared: Arc<Shared>,
    /// the download being played from (a URL)
    dl: Option<Arc<stream::Inner>>,
    /// the picture's reader (a video on screen)
    vr: Option<Reader>,
    /// the sound's reader (None: no sound or no speakers)
    ar: Option<Reader>,
    out: Option<Output>,
    fit: Fit,
    speakers: (u32, u16),
    duration: f64,
    /// media time at clock zero
    base: f64,
    /// the first sound after a seek sets `base`
    need_base: bool,
    /// no sound: a wall clock
    wall_from: Option<Instant>,
    wall_acc: f64,
    pending: Option<(f64, Sample)>,
    /// show the next picture even while paused (first frame, seek)
    show_one: bool,
    visible: bool,
    video_from: f64,
    /// end of the sound queued so far
    audio_end: f64,
    ended: bool,
    playing: bool,
    scratch: Vec<f32>,
    last_pos: Instant,
    /// pictures shown / skipped late since the last report (debug log)
    shown: u32,
    skipped: u32,
    last_report: Instant,
}

impl Play {
    fn has_sound(&self) -> bool {
        self.out.is_some() && self.ar.is_some()
    }

    fn clock(&self) -> f64 {
        if self.has_sound() {
            if self.need_base {
                return self.base;
            }
            let played = self.shared.queue.played.load(Ordering::Relaxed) as f64;
            self.base + played / self.speakers.0 as f64
        } else {
            self.base
                + self.wall_acc
                + self
                    .wall_from
                    .map(|t| t.elapsed().as_secs_f64())
                    .unwrap_or(0.0)
        }
    }

    fn set_playing(&mut self, on: bool) {
        if on == self.playing {
            return;
        }
        self.playing = on;
        if let Some(o) = self.out.as_mut() {
            o.set_playing(on);
        }
        if on {
            self.wall_from = Some(Instant::now());
        } else if let Some(t) = self.wall_from.take() {
            self.wall_acc += t.elapsed().as_secs_f64();
        }
    }

    fn video_live(&self) -> bool {
        self.vr.is_some() && self.visible
    }

    /// Jump: everything queued goes
    fn seek(&mut self, t: f64) -> Result<(), String> {
        let d = self.duration;
        let t = if d > 0.0 { t.clamp(0.0, d) } else { t.max(0.0) };
        if let Some(r) = self.ar.as_mut() {
            r.seek(t).map_err(|e| format!("{e:#}"))?;
        }
        if let Some(r) = self.vr.as_mut() {
            r.seek(t).map_err(|e| format!("{e:#}"))?;
        }
        self.pending = None;
        self.shared.queue.clear();
        self.fit.reset();
        self.base = t;
        self.need_base = true;
        self.wall_acc = 0.0;
        if self.wall_from.is_some() {
            self.wall_from = Some(Instant::now());
        }
        self.video_from = t;
        self.audio_end = t;
        self.ended = false;
        self.show_one = self.video_live();
        self.shared.set_position(t);
        Ok(())
    }

    /// The picture again from the sound's time, the sound untouched
    /// (after a size change or coming back on screen)
    fn realign(&mut self) -> Result<(), String> {
        let t = self.clock();
        if let Some(r) = self.vr.as_mut() {
            r.seek(t).map_err(|e| format!("{e:#}"))?;
        }
        self.pending = None;
        self.video_from = t;
        self.show_one = self.video_live();
        Ok(())
    }

    fn publish(&mut self, sample: &Sample) {
        let Some(size) = self.vr.as_ref().map(|r| r.out) else {
            return;
        };
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        let mut bgra = Vec::new();
        match mf::copy_video(sample, size, &mut bgra) {
            Ok(()) => {
                *self.shared.frame.lock() = Some(Frame {
                    width: size.0,
                    height: size.1,
                    bgra,
                });
                self.shared.bump();
                self.shown += 1;
            }
            Err(e) => log::debug!("media: frame: {e:#}"),
        }
    }

    fn wait(&self, d: Duration) {
        let mut c = self.shared.ctl.lock();
        if !c.quit && c.seek.is_none() && !c.display_changed && !c.visible_changed {
            self.shared.cv.wait_for(&mut c, d);
        }
    }

    /// Queue sound up to AHEAD_SECS (a few reads at most per call)
    fn top_up_sound(&mut self) -> Result<(), String> {
        let (rate, ch) = (self.speakers.0 as f64, self.speakers.1 as f64);
        for _ in 0..16 {
            let Some(ar) = self.ar.as_mut() else {
                return Ok(());
            };
            if self.shared.queue.queued() as f64 / ch / rate > AHEAD_SECS {
                return Ok(());
            }
            match ar.read().map_err(|e| format!("{e:#}"))? {
                Read::Audio { pts, sample } => {
                    self.scratch.clear();
                    if mf::copy_audio(&sample, &mut self.scratch).is_err() {
                        continue;
                    }
                    let (frate, fch) = ar.audio_format.unwrap_or(self.speakers);
                    let fch = fch.max(1) as usize;
                    let frames = self.scratch.len() / fch;
                    let end = pts + frames as f64 / frate as f64;
                    if end <= self.audio_end {
                        continue;
                    }
                    let skip = if pts < self.audio_end {
                        (((self.audio_end - pts) * frate as f64) as usize).min(frames)
                    } else {
                        0
                    };
                    if self.need_base {
                        self.base = pts.max(self.audio_end);
                        self.need_base = false;
                        self.shared.queue.played.store(0, Ordering::Relaxed);
                    }
                    self.audio_end = end;
                    let mut q = self.shared.queue.samples.lock();
                    self.fit.push(&self.scratch[skip * fch..], &mut q);
                }
                Read::End => return Ok(()),
                Read::Nothing | Read::Video { .. } => {}
            }
        }
        Ok(())
    }

    /// The next picture to show into `pending`; late ones are skipped
    /// without being copied. False at the end.
    fn next_picture(&mut self) -> Result<bool, String> {
        let now = self.clock();
        for _ in 0..30 {
            let Some(vr) = self.vr.as_mut() else {
                return Ok(false);
            };
            match vr.read().map_err(|e| format!("{e:#}"))? {
                Read::Video { pts, sample } => {
                    let dur = mf::sample_duration(&sample).max(0.001);
                    if self.show_one {
                        if pts + dur < self.video_from {
                            continue;
                        }
                    } else if pts + dur < now - LATE_SECS {
                        self.skipped += 1;
                        continue;
                    }
                    self.pending = Some((pts, sample));
                    return Ok(true);
                }
                Read::End => return Ok(false),
                Read::Nothing | Read::Audio { .. } => {}
            }
        }
        Ok(true)
    }

    fn sound_done(&self) -> bool {
        !self.has_sound()
            || (self.ar.as_ref().is_some_and(|r| r.done()) && self.shared.queue.queued() == 0)
    }

    fn picture_done(&self) -> bool {
        if !self.video_live() {
            // no picture to follow: a silent hidden video ends by the clock
            return self.has_sound() || self.duration <= 0.0 || self.clock() >= self.duration;
        }
        self.pending.is_none() && self.vr.as_ref().is_some_and(|r| r.done())
    }

    fn run(&mut self) -> Exit {
        loop {
            // what the UI asked for
            let (play, seek, size, visible) = {
                let mut c = self.shared.ctl.lock();
                if c.quit {
                    return Exit::Quit;
                }
                let size = c.display_changed.then_some(c.display);
                let visible = c.visible_changed.then_some(c.visible);
                c.display_changed = false;
                c.visible_changed = false;
                (c.play, c.seek.take(), size, visible)
            };
            if let Some(t) = seek
                && let Err(e) = self.seek(t)
            {
                return Exit::Failed(e);
            }
            let mut realign = false;
            if let Some(v) = visible
                && v != self.visible
            {
                self.visible = v;
                self.pending = None;
                realign |= v;
            }
            if let Some(max) = size
                && let Some(vr) = self.vr.as_mut()
                && let Some(natural) = vr.natural
            {
                let want = mf::fit(natural, max);
                if want != vr.out {
                    match vr.set_video_size(want) {
                        Ok(()) => realign = true,
                        Err(e) => log::debug!("media: resize: {e:#}"),
                    }
                }
            }
            if realign
                && seek.is_none()
                && self.video_live()
                && let Err(e) = self.realign()
            {
                return Exit::Failed(e);
            }
            let go = play && !self.ended;
            self.set_playing(go);
            if let Some(d) = &self.dl {
                if go {
                    d.set_ahead(stream::AHEAD);
                }
                self.shared.set_buffered(d.buffered());
            }
            if self.shared.queue.broken.load(Ordering::Relaxed) && self.out.is_some() {
                // speakers unplugged: the system's default from now on
                drop(self.out.take());
                if let Ok(mut o) = Output::open("", self.shared.queue.clone())
                    && (o.rate, o.channels) == self.speakers
                {
                    o.set_playing(self.playing);
                    self.out = Some(o);
                }
                if self.out.is_none() {
                    log::info!("media: speakers gone; the sound stops");
                    self.base = self.clock();
                    self.wall_acc = 0.0;
                    self.wall_from = self.playing.then(Instant::now);
                }
            }
            let state = if self.ended {
                State::Ended
            } else if go {
                State::Playing
            } else {
                State::Paused
            };
            self.shared.set_state(state);
            if go && self.last_report.elapsed() > Duration::from_secs(2) {
                log::debug!(
                    "media: at {:.2} s, {} pictures shown, {} late, {:.2} s of sound queued",
                    self.clock(),
                    self.shown,
                    self.skipped,
                    self.shared.queue.queued() as f64
                        / self.speakers.1.max(1) as f64
                        / self.speakers.0 as f64
                );
                self.shown = 0;
                self.skipped = 0;
                self.last_report = Instant::now();
            }
            if go || self.last_pos.elapsed() > Duration::from_millis(100) {
                let now = self.clock();
                let d = self.duration;
                self.shared
                    .set_position(if d > 0.0 { now.min(d) } else { now });
                self.last_pos = Instant::now();
            }

            if !go && !self.show_one {
                // paused, ended, or nothing to show: sleep until asked
                let mut c = self.shared.ctl.lock();
                if !c.quit
                    && c.seek.is_none()
                    && !c.display_changed
                    && !c.visible_changed
                    && c.play == play
                {
                    // a poster lets go at once, once its picture is out
                    if c.poster && !c.play {
                        drop(c);
                        return Exit::Suspend(self.clock());
                    }
                    let slept = self.shared.cv.wait_for(&mut c, SUSPEND_AFTER).timed_out();
                    if slept && !c.play && c.seek.is_none() && !c.quit {
                        drop(c);
                        return Exit::Suspend(self.clock());
                    }
                }
                continue;
            }

            if go && let Err(e) = self.top_up_sound() {
                return Exit::Failed(e);
            }
            if self.video_live()
                && self.pending.is_none()
                && !self.vr.as_ref().is_some_and(|r| r.done())
            {
                match self.next_picture() {
                    Ok(_) => {}
                    Err(e) => return Exit::Failed(e),
                }
            }
            if let Some((pts, sample)) = self.pending.take() {
                if self.show_one {
                    self.show_one = false;
                    self.publish(&sample);
                    continue;
                }
                let now = self.clock();
                if pts <= now + 0.004 {
                    if pts >= now - LATE_SECS {
                        self.publish(&sample);
                    }
                    continue;
                }
                self.pending = Some((pts, sample));
                self.wait(Duration::from_secs_f64((pts - now).clamp(0.001, 0.02)));
                continue;
            }
            if self.show_one && (!self.video_live() || self.vr.as_ref().is_some_and(|r| r.done())) {
                self.show_one = false;
            }
            if !go {
                continue;
            }
            if self.sound_done() && self.picture_done() {
                self.ended = true;
                self.shared.ctl.lock().play = false;
                self.set_playing(false);
                if self.duration > 0.0 {
                    self.shared.set_position(self.duration);
                }
                self.shared.set_state(State::Ended);
                continue;
            }
            // waiting for the speakers to drain the queue
            self.wait(Duration::from_millis(20));
        }
    }
}
