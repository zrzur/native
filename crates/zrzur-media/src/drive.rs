//! What every system's player thread shares: waiting for a load, the
//! download of a URL (kept across suspends, let go when evicted), and what
//! a session's end means. The session itself (decoders, sound, pictures) is
//! the system's own: Media Foundation (`player.rs`), GStreamer (`gst.rs`),
//! AVFoundation (`avf.rs`).

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::stream::{self, Download};
use crate::{Shared, State};

/// How a session ended
pub(crate) enum Exit {
    Quit,
    Failed(String),
    /// paused long enough (or a poster done, or evicted): decoders, the
    /// graphics device and the speaker stream are let go (RAM back); play
    /// or seek opens again here
    Suspend(f64),
}

/// Paused this long, a player lets go of what it holds (a video full screen:
/// some 200 MB of decoder and pictures; it was 30 s). Play opens it again
pub(crate) const SUSPEND_AFTER: Duration = Duration::from_secs(8);

/// The player thread: wait for a load, run a session, again until quit
pub(crate) fn drive(
    shared: &Arc<Shared>,
    mut session: impl FnMut(&Arc<Shared>, &mut Option<Download>) -> Exit,
) {
    // a URL's download stays for the player's life (a suspend keeps it;
    // an eviction lets it go, see `crate::make_room`)
    let mut temp: Option<Download> = None;
    loop {
        // wait for a load (first play / preload / poster, or "Try again")
        {
            let mut c = shared.ctl.lock();
            loop {
                if c.evict {
                    c.evict = false;
                    if temp.take().is_some() {
                        log::debug!("media: download let go (temp files over their cap)");
                    }
                    *shared.held.lock() = None;
                }
                if c.load || c.quit {
                    break;
                }
                shared.cv.wait(&mut c);
            }
            if c.quit {
                return;
            }
        }
        // a poster waits for its turn (a few at a time, nearest first)
        let poster = {
            let c = shared.ctl.lock();
            c.poster && !c.play
        };
        let asked = Instant::now();
        if poster {
            *shared.slot.lock() = crate::poster_slot(shared);
        }
        let waited = asked.elapsed();
        let exit = session(shared, &mut temp);
        drop(shared.slot.lock().take());
        if poster {
            log::debug!(
                "media: poster in {} ms (waited {} ms for a turn)",
                asked.elapsed().as_millis(),
                waited.as_millis()
            );
        }
        match exit {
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
                *shared.held.lock() = None;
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

/// A session's start: Loading shown (not after a suspend: the picture and
/// time stay), a URL's download started (progressive: readers start on
/// the first bytes) and told how far ahead to fetch. Returns whether this
/// is a poster (first picture and duration only).
#[cfg_attr(target_os = "macos", allow(dead_code))] // (AVPlayer reads URLs itself)
pub(crate) fn begin(shared: &Arc<Shared>, temp: &mut Option<Download>) -> Result<bool, Exit> {
    let poster = shared.ctl.lock().poster;
    if !shared.suspended.load(Ordering::Relaxed) {
        shared.set_state(State::Loading);
    }
    let src = &shared.src;
    let remote = src.starts_with("http://") || src.starts_with("https://");
    if remote && temp.is_none() {
        match Download::start(src) {
            Ok(d) => {
                *shared.held.lock() = Some(d.inner.path().to_path_buf());
                *temp = Some(d);
            }
            Err(e) => {
                if shared.ctl.lock().quit {
                    return Err(Exit::Quit);
                }
                return Err(Exit::Failed(format!("{e:#}")));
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
    Ok(poster)
}

/// The largest size within `max` with the picture's shape (even sides,
/// never larger than the picture itself); `max` (0, 0): the natural size
#[cfg_attr(windows, allow(dead_code))] // (Linux, macOS sessions)
pub(crate) fn fit(natural: (u32, u32), max: (u32, u32)) -> (u32, u32) {
    let (w, h) = (natural.0.max(1), natural.1.max(1));
    if max.0 == 0 || max.1 == 0 {
        return (w & !1, h & !1);
    }
    let s = (max.0 as f64 / w as f64)
        .min(max.1 as f64 / h as f64)
        .min(1.0);
    let ow = ((w as f64 * s).round() as u32).max(2) & !1;
    let oh = ((h as f64 * s).round() as u32).max(2) & !1;
    (ow, oh)
}

#[cfg(test)]
mod tests {
    #[test]
    fn fit_keeps_shape() {
        assert_eq!(super::fit((1080, 1920), (236, 420)), (236, 420));
        assert_eq!(super::fit((1920, 1080), (854, 480)), (852, 480));
        assert_eq!(super::fit((640, 360), (1920, 1080)), (640, 360));
        assert_eq!(super::fit((641, 361), (0, 0)), (640, 360));
    }
}
