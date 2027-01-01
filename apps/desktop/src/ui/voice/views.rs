//! (lane callvideo) Which videos of a call are on screen now, and how big:
//! the native side of the web's `adaptiveStream` (rtc/state.tsx). Every
//! view that draws a received camera or screen tells [`shown`] its size
//! while it paints; the call then receives each camera at the layer that
//! fits its tile (`Call::set_views`) and none of the videos that are not
//! drawn (a hidden tab or pane, a closed strip, a folded part). A whole
//! call off screen (another page, a minimised window) is already turned
//! off by `VoiceState::mark_seen`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::voice::VideoKey;

/// A video drawn this long before the newest one is no longer on screen:
/// every window redraws the call within this when its videos move
const STALE: Duration = Duration::from_millis(1000);

thread_local! {
    static DRAWN: RefCell<HashMap<VideoKey, (f32, f32, Instant)>> = RefCell::new(HashMap::new());
}

/// `key` is drawn now at `w` × `h` logical px (the biggest wins when it is
/// drawn twice, e.g. in the call window and the overlay)
pub fn shown(key: &VideoKey, w: f32, h: f32) {
    let now = Instant::now();
    DRAWN.with(|d| {
        let mut d = d.borrow_mut();
        let e = d.entry(key.clone()).or_insert((0., 0., now));
        if now.duration_since(e.2) > Duration::from_millis(30) {
            *e = (w, h, now);
        } else {
            *e = (e.0.max(w), e.1.max(h), now);
        }
    });
}

/// The videos on screen and their size in device px (`scale`: the
/// window's scale factor). `None`: no view reported any (an older view
/// draws the call: everything stays on).
pub fn on_screen(scale: f32) -> Option<HashMap<VideoKey, (u32, u32)>> {
    DRAWN.with(|d| {
        let mut d = d.borrow_mut();
        let newest = d.values().map(|v| v.2).max()?;
        d.retain(|_, v| newest.duration_since(v.2) < STALE * 10);
        Some(
            d.iter()
                .filter(|(_, v)| newest.duration_since(v.2) < STALE)
                .map(|(k, v)| {
                    (
                        k.clone(),
                        (
                            (v.0 * scale).round().max(1.) as u32,
                            (v.1 * scale).round().max(1.) as u32,
                        ),
                    )
                })
                .collect(),
        )
    })
}

/// The scale factor of the app's first window (device px per logical px),
/// read again every 2 s
pub fn scale(cx: &mut gpui::App) -> f32 {
    thread_local! {
        static SCALE: std::cell::Cell<Option<(f32, Instant)>> = const { std::cell::Cell::new(None) };
    }
    if let Some((s, at)) = SCALE.with(|c| c.get())
        && at.elapsed() < Duration::from_secs(2)
    {
        return s;
    }
    let s = cx
        .windows()
        .first()
        .and_then(|w| w.update(cx, |_, window, _| window.scale_factor()).ok())
        .unwrap_or(1.);
    SCALE.with(|c| c.set(Some((s, Instant::now()))));
    s
}

/// This video is no longer wanted by the view that drew it
pub fn forget(key: &VideoKey) {
    DRAWN.with(|d| d.borrow_mut().remove(key));
}

/// Forget every video (the call ended)
pub fn clear() {
    DRAWN.with(|d| d.borrow_mut().clear());
}

#[cfg(test)]
mod tests {
    use super::*;
    use zrzur_voice::VideoSource;

    #[test]
    fn drawn_videos_are_on_screen_at_device_size() {
        clear();
        assert!(on_screen(1.).is_none());
        let k = ("a".to_owned(), VideoSource::Camera);
        shown(&k, 320., 180.);
        let on = on_screen(1.5).unwrap();
        assert_eq!(on.get(&k), Some(&(480, 270)));
    }
}
