//! How scrolling feels (Settings › Accessibility › Scrolling): the speed of
//! the mouse wheel and the touchpad, smooth wheel scrolling, and when the
//! scrollbars show. Kept on this device in `scrolling.json` in the data
//! folder; applied to every window through GPUI's scroll feel
//! (`vendor/gpui/src/scroll_feel.rs`) and the kit's scrollbar theme.
//!
//! The web has no such settings (a browser scrolls with the system's
//! settings); the numbers follow a browser: 100 px a wheel notch at
//! Windows' default of 3 lines, a notch played over about 160 ms.

use std::sync::Mutex;

use gpui::{App, px};
use serde::{Deserialize, Serialize};

/// How far one wheel notch or touchpad swipe moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    Slower,
    #[default]
    Normal,
    Faster,
}

impl Speed {
    /// The factor on every scroll distance.
    pub fn factor(self) -> f32 {
        match self {
            Speed::Slower => 0.6,
            Speed::Normal => 1.,
            Speed::Faster => 1.6,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Speed::Slower => "slower",
            Speed::Normal => "normal",
            Speed::Faster => "faster",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "slower" => Speed::Slower,
            "faster" => Speed::Faster,
            _ => Speed::Normal,
        }
    }
}

/// When the scrollbars show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Bars {
    Always,
    /// While scrolling and when the pointer is over the bar (like the web's
    /// thin scrollbars that show on hover)
    #[default]
    Hover,
    Hidden,
}

impl Bars {
    pub fn key(self) -> &'static str {
        match self {
            Bars::Always => "always",
            Bars::Hover => "hover",
            Bars::Hidden => "hidden",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "always" => Bars::Always,
            "hidden" => Bars::Hidden,
            _ => Bars::Hover,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scrolling {
    pub speed: Speed,
    pub smooth: bool,
    pub bars: Bars,
}

impl Default for Scrolling {
    fn default() -> Self {
        Self {
            speed: Speed::Normal,
            smooth: false,
            bars: Bars::Hover,
        }
    }
}

/// One wheel line: browsers scroll 100 px a notch of 3 lines.
pub const WHEEL_LINE: f32 = 100. / 3.;

impl Scrolling {
    /// What GPUI is told. Smooth scrolling is off while motion is reduced.
    pub fn feel(&self, reduced_motion: bool) -> gpui::ScrollFeel {
        gpui::ScrollFeel {
            line: px(WHEEL_LINE),
            speed: self.speed.factor(),
            smooth: self.smooth && !reduced_motion,
        }
    }
}

static NOW: Mutex<Option<Scrolling>> = Mutex::new(None);

fn file() -> std::path::PathBuf {
    crate::session::data_dir().join("scrolling.json")
}

/// The settings in effect (read from disk once).
pub fn get() -> Scrolling {
    let mut guard = NOW.lock().unwrap_or_else(|e| e.into_inner());
    *guard.get_or_insert_with(|| {
        std::fs::read_to_string(file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    })
}

/// Saves and applies new settings.
pub fn set(s: Scrolling, cx: &mut App) {
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
    if let Ok(text) = serde_json::to_string(&s) {
        let _ = std::fs::write(file(), text);
    }
    apply(cx);
    cx.refresh_windows();
}

/// Tells GPUI and the scrollbars (at start, after a change, and when
/// reduced motion changes).
pub fn apply(cx: &mut App) {
    // once: reduced motion changing turns smooth scrolling off or on again
    static WATCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !WATCHING.swap(true, std::sync::atomic::Ordering::Relaxed) {
        cx.observe_global::<crate::ui::kit::motion::MotionSettings>(|cx| {
            let s = get();
            gpui::set_scroll_feel(s.feel(crate::ui::kit::motion::reduced(cx)));
        })
        .detach();
    }
    let s = get();
    gpui::set_scroll_feel(s.feel(crate::ui::kit::motion::reduced(cx)));
    gpui_base::set_scrollbars_hidden(s.bars == Bars::Hidden);
    let mode = match s.bars {
        Bars::Always => gpui_base::ScrollbarMode::Always,
        Bars::Hover | Bars::Hidden => gpui_base::ScrollbarMode::Hover,
    };
    if gpui_component::Theme::global(cx).scrollbar_mode != mode {
        gpui_component::Theme::set_scrollbar_mode(mode, cx);
    }
}

/// A vertical scrollbar over a scroll area (absolute, full size: put it last
/// in a `relative()` parent around the area). On the start side's opposite
/// edge: the right in English, the left in Arabic, as a browser does.
/// A scroll handle kept by name for a scrolling part that has no view of
/// its own to keep one (the member list, the side panels), so its
/// scrollbar knows where it is from frame to frame.
pub fn handle(id: &str) -> gpui::ScrollHandle {
    thread_local! {
        static HANDLES: std::cell::RefCell<std::collections::HashMap<String, gpui::ScrollHandle>> = Default::default();
    }
    HANDLES.with(|h| h.borrow_mut().entry(id.to_owned()).or_default().clone())
}

/// [`handle`] for a `uniform_list`.
pub fn list_handle(id: &'static str) -> gpui::UniformListScrollHandle {
    thread_local! {
        static HANDLES: std::cell::RefCell<std::collections::HashMap<&'static str, gpui::UniformListScrollHandle>> = Default::default();
    }
    HANDLES.with(|h| {
        h.borrow_mut()
            .entry(id)
            .or_insert_with(gpui::UniformListScrollHandle::new)
            .clone()
    })
}

/// The slim, Discord-like scrollbar: a rounded thumb in the theme's colour,
/// no track and no box, laid over the content (it takes no room, nothing
/// shifts). 4 px wide, 6 px under the pointer or while dragged; the strip
/// that takes the pointer is 10 px, so rows keep their own buttons.
pub const TRACK: f32 = 10.;
pub const THUMB: f32 = 4.;
pub const THUMB_HOVER: f32 = 6.;

/// Where scrollbars are drawn (Maher 2026-12-19): only on the chat's message
/// list (threads included) and the member list, and only when the content is
/// very long: at least this many times the visible height (what is out of
/// view is more than twice what is shown). Everything else scrolls with the
/// wheel and draws no bar; the Always / On hover / Hidden setting applies
/// within this rule.
pub const LONG_RATIO: f32 = 3.;

/// A scrollbar over the box it is a child of (the box needs `.relative()`
/// and must not scroll itself: the scrolling part is a sibling).
///
/// Used only by the chat and the member list. Drawn only when the content is
/// at least [`LONG_RATIO`] times the visible height (and really spills past
/// it, [`gpui_base::MIN_OVERFLOW`]): a shorter list never shows one, whatever
/// the setting.
pub fn bar<H: gpui_base::ScrollbarHandle + Clone>(
    handle: &H,
    id: impl Into<gpui::ElementId>,
) -> gpui_base::Scrollbar {
    let placement = if crate::ui::is_rtl() {
        gpui_base::ScrollbarPlacement::BottomLeft
    } else {
        gpui_base::ScrollbarPlacement::BottomRight
    };
    let round = px(999.);
    let (normal_inset, hover_inset) = (px((TRACK - THUMB) / 2.), px((TRACK - THUMB_HOVER) / 2.));
    gpui_base::Scrollbar::vertical(handle)
        .id(id)
        .placement(placement)
        .min_content_ratio(LONG_RATIO)
        .styles(|s| {
            s.track(|t| t.width(px(TRACK)).bg(gpui::transparent_black()))
                .track_hover(|t| t.width(px(TRACK)).bg(gpui::transparent_black()))
                .track_active(|t| {
                    t.width(px(TRACK))
                        .bg(gpui::transparent_black())
                        .border_color(gpui::transparent_black())
                })
                .thumb(|t| {
                    t.width(px(THUMB))
                        .inset(normal_inset)
                        .radius(round)
                        .min_length(px(32.))
                })
                .thumb_hover(|t| {
                    t.width(px(THUMB_HOVER))
                        .inset(hover_inset)
                        .radius(round)
                        .min_length(px(32.))
                })
                .thumb_active(|t| {
                    t.width(px(THUMB_HOVER))
                        .inset(hover_inset)
                        .radius(round)
                        .min_length(px(32.))
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_scale_the_distance() {
        let normal = Scrolling::default().feel(false);
        // a notch (3 lines) is 100 px, as in a browser
        assert!((f32::from(normal.line) * 3. * normal.speed - 100.).abs() < 0.01);
        let slower = Scrolling {
            speed: Speed::Slower,
            ..Default::default()
        }
        .feel(false);
        let faster = Scrolling {
            speed: Speed::Faster,
            ..Default::default()
        }
        .feel(false);
        assert!(slower.speed < normal.speed && normal.speed < faster.speed);
    }

    /// 27.0.1: a wheel notch in any chat closed the app. The chat's scroll
    /// handler asks the list where it is, and GPUI's list called it while
    /// it was still borrowed. The vendored list now calls it once it is
    /// free (gpui's own tests do not run in this workspace, so the change is
    /// guarded here; on screen: test-27.0.1/ov/wheel.ps1).
    #[test]
    fn the_list_tells_its_scroll_handler_once_it_is_free() {
        let list = include_str!("../../../../vendor/gpui/src/elements/list.rs");
        assert!(list.contains("let handler = list_state.0.borrow_mut().scroll_handler.take();"));
        assert!(!list.contains("if let Some(handler) = self.scroll_handler.as_mut()"));
    }

    #[test]
    fn reduced_motion_turns_smooth_off() {
        // smooth is off by default since 27.0.1; turned on, reduced motion still stops it
        let s = Scrolling {
            smooth: true,
            ..Scrolling::default()
        };
        assert!(!Scrolling::default().smooth);
        assert!(s.feel(false).smooth);
        assert!(!s.feel(true).smooth);
        assert!(!Scrolling { smooth: false, ..s }.feel(false).smooth);
    }

    /// GPUI's smooth wheel (vendor/gpui/src/scroll_feel.rs, whose own tests
    /// do not run in this workspace): a notch glides over a few frames,
    /// covers exactly its distance, and a slow frame catches up.
    #[test]
    fn a_smooth_notch_lands_exactly() {
        use std::time::Duration;
        let frame = Duration::from_millis(16);
        let (mut left, mut frames, mut moved) = (100.0f32, 0, 0.0f32);
        while left != 0. {
            let step = gpui::smooth_step(left, frame);
            moved += step;
            left -= step;
            frames += 1;
            assert!(frames < 30);
        }
        assert!((5..=12).contains(&frames), "{frames} frames");
        assert!((moved - 100.).abs() < 1e-3);
        assert!(
            gpui::smooth_step(100., Duration::from_millis(50)) > gpui::smooth_step(100., frame)
        );
        // backwards the same
        assert!(gpui::smooth_step(-100., frame) < 0.);
    }

    /// A short pane never gets a scrollbar: no overflow, or only a few
    /// pixels (rounding, a trailing margin), draws nothing; real overflow
    /// does. A pane that passes its trailing space draws only past it.
    #[test]
    fn only_real_overflow_draws_a_bar() {
        use gpui_base::{MIN_OVERFLOW, overflows};
        let view = px(600.);
        assert!(!overflows(px(300.), view, MIN_OVERFLOW));
        assert!(!overflows(view, view, MIN_OVERFLOW));
        assert!(!overflows(view + px(1.), view, MIN_OVERFLOW));
        assert!(!overflows(view + MIN_OVERFLOW, view, MIN_OVERFLOW));
        assert!(overflows(view + MIN_OVERFLOW + px(1.), view, MIN_OVERFLOW));
        assert!(overflows(px(5000.), view, MIN_OVERFLOW));
        // settings: 72 px of bottom padding is not content
        assert!(!overflows(view + px(70.), view, px(72.)));
        assert!(overflows(view + px(73.), view, px(72.)));
        // a negative threshold is treated as none
        assert!(!overflows(view, view, px(-5.)));
    }

    /// Chat and member list: a bar only for very long content, at least
    /// three times the visible height.
    #[test]
    fn only_very_long_lists_draw_a_bar() {
        use gpui_base::{MIN_OVERFLOW, shows_scrollbar};
        let view = px(600.);
        let shows = |content: f32| shows_scrollbar(px(content), view, MIN_OVERFLOW, LONG_RATIO);
        assert!(!shows(300.));
        assert!(!shows(600.));
        assert!(!shows(1200.)); // one more screen below: wheel only
        assert!(!shows(1799.));
        assert!(shows(1800.)); // twice the visible height out of view
        assert!(shows(20_000.));
        // without a ratio any real overflow counts
        assert!(shows_scrollbar(px(700.), view, MIN_OVERFLOW, 0.));
        // a tiny viewport still needs real overflow
        assert!(!shows_scrollbar(px(0.), px(0.), MIN_OVERFLOW, LONG_RATIO));
    }

    #[test]
    fn the_bar_is_slim_and_fits_its_strip() {
        assert!(THUMB < THUMB_HOVER && THUMB_HOVER < TRACK);
        assert!(THUMB <= 4.);
    }

    #[test]
    fn keys_round_trip_and_unknown_is_default() {
        for sp in [Speed::Slower, Speed::Normal, Speed::Faster] {
            assert_eq!(Speed::from_key(sp.key()), sp);
        }
        for b in [Bars::Always, Bars::Hover, Bars::Hidden] {
            assert_eq!(Bars::from_key(b.key()), b);
        }
        assert_eq!(Speed::from_key("warp"), Speed::Normal);
        let old: Scrolling = serde_json::from_str("{\"speed\":\"faster\"}").unwrap();
        assert_eq!(
            old,
            Scrolling {
                speed: Speed::Faster,
                ..Default::default()
            }
        );
    }
}
