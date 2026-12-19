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
        Self { speed: Speed::Normal, smooth: true, bars: Bars::Hover }
    }
}

/// One wheel line: browsers scroll 100 px a notch of 3 lines.
pub const WHEEL_LINE: f32 = 100. / 3.;

impl Scrolling {
    /// What GPUI is told. Smooth scrolling is off while motion is reduced.
    pub fn feel(&self, reduced_motion: bool) -> gpui::ScrollFeel {
        gpui::ScrollFeel { line: px(WHEEL_LINE), speed: self.speed.factor(), smooth: self.smooth && !reduced_motion }
    }
}

static NOW: Mutex<Option<Scrolling>> = Mutex::new(None);

fn file() -> std::path::PathBuf {
    crate::session::data_dir().join("scrolling.json")
}

/// The settings in effect (read from disk once).
pub fn get() -> Scrolling {
    let mut guard = NOW.lock().unwrap_or_else(|e| e.into_inner());
    *guard.get_or_insert_with(|| std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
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
    HANDLES.with(|h| h.borrow_mut().entry(id).or_insert_with(gpui::UniformListScrollHandle::new).clone())
}

/// A scrollbar over the box it is a child of (the box needs `.relative()`
/// and must not scroll itself: the scrolling part is a sibling).
pub fn bar<H: gpui_base::ScrollbarHandle + Clone>(handle: &H, id: impl Into<gpui::ElementId>) -> gpui_base::Scrollbar {
    let placement =
        if crate::ui::is_rtl() { gpui_base::ScrollbarPlacement::BottomLeft } else { gpui_base::ScrollbarPlacement::BottomRight };
    gpui_base::Scrollbar::vertical(handle).id(id).placement(placement)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_scale_the_distance() {
        let normal = Scrolling::default().feel(false);
        // a notch (3 lines) is 100 px, as in a browser
        assert!((f32::from(normal.line) * 3. * normal.speed - 100.).abs() < 0.01);
        let slower = Scrolling { speed: Speed::Slower, ..Default::default() }.feel(false);
        let faster = Scrolling { speed: Speed::Faster, ..Default::default() }.feel(false);
        assert!(slower.speed < normal.speed && normal.speed < faster.speed);
    }

    #[test]
    fn reduced_motion_turns_smooth_off() {
        let s = Scrolling::default();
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
        assert!(gpui::smooth_step(100., Duration::from_millis(50)) > gpui::smooth_step(100., frame));
        // backwards the same
        assert!(gpui::smooth_step(-100., frame) < 0.);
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
        assert_eq!(old, Scrolling { speed: Speed::Faster, ..Default::default() });
    }
}
