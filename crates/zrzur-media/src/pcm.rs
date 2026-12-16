//! (lane media) A sound-only session over decoded PCM: Opus voice notes
//! (`opus.rs`) that the system's reader cannot open. The whole file is
//! decoded once (a 5-minute voice note is ~55 MB of f32 mono at most; the
//! usual 10 s, 2 MB) and fed to the speakers through the same queue,
//! resampler and clock as `player.rs`, so play, pause, seek, volume, the
//! one-at-a-time turn, speaker changes and the 30 s suspend all behave the
//! same.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::drive::{Exit, SUSPEND_AFTER};
use crate::opus::{self, Pcm};
use crate::output::{Fit, Output};
use crate::{Shared, State};

/// Sound queued ahead of the speakers
const AHEAD_SECS: f64 = 0.5;

/// Whether `path` is an Ogg/WebM file this module should play.
pub(crate) fn wants(path: &str) -> bool {
    if !opus::available() {
        return false;
    }
    let mut head = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head))
        .is_ok()
        && opus::is_candidate(&head)
}

/// Play the complete file at `path` (decoded here) until quit, suspend or
/// failure.
pub(crate) fn session(shared: &Arc<Shared>, path: &str) -> Exit {
    let pcm = match opus::decode_file(std::path::Path::new(path)) {
        Ok(p) => p,
        Err(e) => return Exit::Failed(format!("{e:#}")),
    };
    let duration = pcm.seconds();
    shared.set_duration(duration);
    shared.set_buffered(1.0);
    shared.has_video.store(false, Ordering::Relaxed);
    shared.suspended.store(false, Ordering::Relaxed);
    log::info!("media: Opus decoded here ({duration:.2} s, {} channels)", pcm.channels);
    // a poster (never asked for sound files) has its duration now
    {
        let c = shared.ctl.lock();
        if c.poster && !c.play {
            drop(c);
            shared.set_state(State::Paused);
            return Exit::Suspend(0.0);
        }
    }
    let device = shared.ctl.lock().device.clone();
    let out = match Output::open(&device, shared.queue.clone()) {
        Ok(o) => o,
        Err(e) => return Exit::Failed(format!("no speakers: {e:#}")),
    };
    let mut s = Session {
        shared: shared.clone(),
        speakers: (out.rate, out.channels),
        fit: Fit::new((opus::RATE, pcm.channels), (out.rate, out.channels)),
        out,
        pcm,
        duration,
        cursor: 0,
        base: 0.0,
        ended: false,
    };
    s.shared.queue.clear();
    s.run()
}

struct Session {
    shared: Arc<Shared>,
    out: Output,
    speakers: (u32, u16),
    fit: Fit,
    pcm: Pcm,
    duration: f64,
    /// next frame of `pcm` to queue
    cursor: usize,
    /// media time at the queue's last clear
    base: f64,
    ended: bool,
}

impl Session {
    fn frames(&self) -> usize {
        self.pcm.samples.len() / self.pcm.channels.max(1) as usize
    }

    fn clock(&self) -> f64 {
        let played = self.shared.queue.played.load(Ordering::Relaxed) as f64;
        (self.base + played / self.speakers.0.max(1) as f64).min(self.duration)
    }

    fn seek(&mut self, t: f64) {
        let t = t.clamp(0.0, self.duration);
        self.out.set_playing(false);
        self.shared.queue.clear();
        self.fit.reset();
        self.cursor = ((t * opus::RATE as f64) as usize).min(self.frames());
        self.base = t;
        self.ended = false;
        self.shared.set_position(t);
    }

    fn top_up(&mut self) {
        let (rate, ch) = (self.speakers.0 as f64, self.speakers.1.max(1) as f64);
        let c = self.pcm.channels.max(1) as usize;
        while self.cursor < self.frames()
            && (self.shared.queue.queued() as f64) / ch / rate < AHEAD_SECS
        {
            let n = (self.frames() - self.cursor).min(opus::RATE as usize / 20);
            let chunk = &self.pcm.samples[self.cursor * c..(self.cursor + n) * c];
            let mut q = self.shared.queue.samples.lock();
            self.fit.push(chunk, &mut q);
            drop(q);
            self.cursor += n;
        }
    }

    fn run(&mut self) -> Exit {
        loop {
            let (play, seek, device) = {
                let mut c = self.shared.ctl.lock();
                if c.quit {
                    return Exit::Quit;
                }
                let device = std::mem::take(&mut c.device_changed).then(|| c.device.clone());
                (c.play, c.seek.take(), device)
            };
            if let Some(t) = seek {
                self.seek(t);
            }
            if let Some(name) = device {
                match Output::open(&name, self.shared.queue.clone()) {
                    Ok(o) if (o.rate, o.channels) == self.speakers => self.out = o,
                    // another rate or layout: opened again at this place
                    _ => return Exit::Suspend(self.clock()),
                }
            }
            if self.shared.queue.broken.load(Ordering::Relaxed) {
                return Exit::Suspend(self.clock());
            }
            let go = play && !self.ended;
            if go {
                self.top_up();
            }
            self.out.set_playing(go);
            let now = self.clock();
            self.shared.set_position(now);
            if go
                && self.cursor >= self.frames()
                && self.shared.queue.queued() == 0
            {
                self.ended = true;
                self.shared.ctl.lock().play = false;
                self.out.set_playing(false);
                self.shared.set_position(self.duration);
                self.shared.set_state(State::Ended);
                continue;
            }
            self.shared.set_state(if self.ended {
                State::Ended
            } else if go {
                State::Playing
            } else {
                State::Paused
            });
            let mut c = self.shared.ctl.lock();
            if c.quit || c.seek.is_some() || c.device_changed || c.play != play {
                continue;
            }
            if go {
                self.shared.cv.wait_for(&mut c, Duration::from_millis(20));
            } else {
                let slept = self.shared.cv.wait_for(&mut c, SUSPEND_AFTER).timed_out();
                if (slept || c.evict) && !c.play && c.seek.is_none() && !c.quit {
                    drop(c);
                    return Exit::Suspend(self.clock());
                }
            }
        }
    }
}
