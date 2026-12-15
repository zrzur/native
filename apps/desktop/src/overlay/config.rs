//! The overlay's settings, as the desktop app keeps them (`config.rs`
//! `overlay*` keys and `overlay::Widgets`), in `overlay.json` next to the
//! native app's other files. Every value is bounded when read.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The widgets, in the order they are drawn
pub const WIDGETS: [&str; 6] = ["voice", "notifications", "activity", "chat", "video", "streams"];

/// One widget: where it was dragged to (share of the screen, -1: its own
/// place), pinned (shown while the overlay is closed), size and opacity
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Widget {
    pub x: f32,
    pub y: f32,
    pub pinned: bool,
    /// 0 small, 1 large
    pub size: u8,
    /// 0.2 to 1
    pub opacity: f32,
}

impl Widget {
    pub fn default_of(name: &str) -> Self {
        // who speaks and new messages stay over the game, like Discord's
        Widget { x: -1., y: -1., pinned: matches!(name, "voice" | "notifications"), size: 0, opacity: 1. }
    }
}

impl Default for Widget {
    fn default() -> Self {
        Self::default_of("")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OverlayConfig {
    /// Shown over games at all (off until the person turns it on)
    pub overlay: bool,
    /// ... and over every other app too
    pub overlay_always: bool,
    /// ... listing only who is speaking
    pub overlay_speaking_only: bool,
    /// 0 top left, 1 top right, 2 bottom left, 3 bottom right
    pub overlay_corner: u8,
    /// The key that opens it ("Shift+Backquote")
    pub overlay_key: String,
    /// New messages over the game
    pub overlay_notifications: bool,
    /// ...but none while Zrzur is open on another screen
    pub overlay_quiet_beside: bool,
    /// Large pictures in the voice box
    pub overlay_big_avatars: bool,
    /// Names: 0 always, 1 while speaking, 2 never
    pub overlay_names: u8,
    pub overlay_widgets: BTreeMap<String, Widget>,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            overlay: false,
            overlay_always: false,
            overlay_speaking_only: true,
            overlay_corner: 0,
            overlay_key: "Shift+Backquote".into(),
            overlay_notifications: true,
            overlay_quiet_beside: true,
            overlay_big_avatars: false,
            overlay_names: 0,
            overlay_widgets: BTreeMap::new(),
        }
    }
}

impl OverlayConfig {
    /// Values from the file, each in range; unknown widgets left out
    pub fn bounded(mut self) -> Self {
        self.overlay_corner = self.overlay_corner.min(3);
        self.overlay_names = self.overlay_names.min(2);
        if super::win::KeyBind::parse(&self.overlay_key).is_none() {
            self.overlay_key = Self::default().overlay_key;
        }
        self.overlay_widgets.retain(|k, _| WIDGETS.contains(&k.as_str()));
        for w in self.overlay_widgets.values_mut() {
            let place = |n: f32| if n.is_finite() && n >= 0. { n.min(1.) } else { -1. };
            w.x = place(w.x);
            w.y = place(w.y);
            w.size = w.size.min(1);
            w.opacity = if w.opacity.is_finite() { w.opacity.clamp(0.2, 1.) } else { 1. };
        }
        self
    }

    pub fn widget(&self, name: &str) -> Widget {
        self.overlay_widgets.get(name).cloned().unwrap_or_else(|| Widget::default_of(name))
    }

    pub fn change_widget(&mut self, name: &str, f: impl FnOnce(&mut Widget)) {
        let mut w = self.widget(name);
        f(&mut w);
        self.overlay_widgets.insert(name.to_owned(), w);
    }

    /// These widgets back in their own place (the web's `movedBack`)
    pub fn moved_back(&mut self, names: &[&str]) {
        for n in names {
            self.change_widget(n, |w| {
                w.x = -1.;
                w.y = -1.;
            });
        }
    }
}

fn file() -> std::path::PathBuf {
    crate::session::data_dir().join("overlay.json")
}

pub fn load() -> OverlayConfig {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|s| serde_json::from_str::<OverlayConfig>(&s).ok())
        .unwrap_or_default()
        .bounded()
}

pub fn save(c: &OverlayConfig) {
    if let Ok(text) = serde_json::to_string_pretty(c) {
        let _ = std::fs::write(file(), text);
    }
}

/// A widget's place and size in logical pixels on its screen
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The label strip over each widget while open
pub const HEAD: f32 = 28.;
const MARGIN: f32 = 16.;

/// A widget's usual size (the overlay page's widths)
pub fn size_of(name: &str, c: &OverlayConfig, screen_h: f32) -> (f32, f32) {
    let big = c.widget(name).size == 1;
    match name {
        "voice" => {
            let pic = if c.overlay_big_avatars { 32. } else { 24. };
            (if big { 320. } else { 270. }, HEAD + 8. * (pic + 4.) + 10.)
        }
        "notifications" => (310., HEAD + 3. * 72. + 10.),
        "activity" => (270., HEAD + 92.),
        // cameras: up to four, one under the other
        "video" => {
            let (w, h) = video_tile(name, big);
            (w + 10., HEAD + 4. * (h + 6.) + 10.)
        }
        // shared screens: up to two
        "streams" => {
            let (w, h) = video_tile(name, big);
            (w + 10., HEAD + 2. * (h + 6.) + 10.)
        }
        _ => (380. + 10., HEAD + (520f32).min(screen_h * 0.62) + 10.),
    }
}

/// One picture in the video (cameras) or streams widget, small or large
pub fn video_tile(name: &str, big: bool) -> (f32, f32) {
    let w = match (name, big) {
        ("streams", false) => 320.,
        ("streams", true) => 480.,
        (_, false) => 200.,
        (_, true) => 320.,
    };
    (w, w * 9. / 16.)
}

/// Where each widget is on a screen of `w` x `h`: where it was dragged to,
/// or its usual place (the voice list in the corner chosen in Settings, new
/// messages beside it toward the middle, what you play under them, the
/// chat past them halfway down). Always wholly on the screen.
pub fn places(c: &OverlayConfig, w: f32, h: f32) -> Vec<(&'static str, Rect)> {
    let at = |name: &'static str, usual: (f32, f32)| {
        let (ww, wh) = size_of(name, c, h);
        let saved = c.widget(name);
        let (x, y) = if saved.x >= 0. && saved.y >= 0. { (saved.x * w, saved.y * h) } else { usual };
        Rect { x: x.clamp(0., (w - ww).max(0.)), y: y.clamp(0., (h - wh).max(0.)), w: ww, h: wh }
    };
    let right = c.overlay_corner == 1 || c.overlay_corner == 3;
    let bottom = c.overlay_corner >= 2;
    let (vw, vh) = size_of("voice", c, h);
    let vx = if right { w - vw - MARGIN } else { MARGIN };
    // top right: under the open overlay's way back to the game
    let vy = match (bottom, right) {
        (true, _) => h - vh - MARGIN * 4.,
        (false, true) => 96. - HEAD,
        (false, false) => MARGIN * 2. - HEAD,
    };
    let voice = at("voice", (vx, vy));
    let (nw, nh) = size_of("notifications", c, h);
    let nx = if right { vx - nw - MARGIN } else { vx + vw + MARGIN };
    let ny = if bottom { h - nh - MARGIN * 4. } else { vy };
    let notes = at("notifications", (nx, ny));
    let (_, ah) = size_of("activity", c, h);
    let ay = if bottom { ny - ah - MARGIN } else { ny + nh + MARGIN };
    let activity = at("activity", (nx, ay));
    let (cw, ch) = size_of("chat", c, h);
    let cx = if right { nx - cw - MARGIN } else { nx + nw + MARGIN };
    let chat = at("chat", (cx, (h - ch) / 2.));
    // cameras under the voice list, shared screens on the other side
    let video = at("video", (vx, if bottom { MARGIN * 2. } else { voice.y + vh + MARGIN }));
    let (sw, _) = size_of("streams", c, h);
    let streams = at("streams", (if right { MARGIN } else { w - sw - MARGIN }, MARGIN * 2. + 60.));
    vec![
        ("voice", voice),
        ("notifications", notes),
        ("activity", activity),
        ("chat", chat),
        ("video", video),
        ("streams", streams),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(r: Rect, w: f32, h: f32) -> bool {
        r.x >= 0. && r.y >= 0. && r.x + r.w <= w && r.y + r.h <= h
    }

    #[test]
    fn widgets_start_in_the_corner_and_stay_on_screen() {
        for corner in 0..4 {
            let c = OverlayConfig { overlay_corner: corner, ..Default::default() };
            for (w, h) in [(1920., 1080.), (1280., 720.)] {
                for (_, r) in places(&c, w, h) {
                    assert!(inside(r, w, h), "{corner} {r:?}");
                }
            }
        }
    }

    #[test]
    fn dragged_widgets_keep_their_share_of_the_screen() {
        let mut c = OverlayConfig::default();
        c.change_widget("chat", |w| {
            w.x = 0.5;
            w.y = 0.25;
        });
        let r = places(&c, 2000., 1000.).into_iter().find(|(n, _)| *n == "chat").unwrap().1;
        assert_eq!((r.x, r.y), (1000., 250.));
        c.moved_back(&["chat"]);
        assert_eq!(c.widget("chat").x, -1.);
    }

    #[test]
    fn odd_values_are_bounded() {
        let mut c: OverlayConfig = serde_json::from_str(
            r#"{"overlayCorner":9,"overlayNames":7,"overlayKey":"Win+X","overlayWidgets":{"voice":{"x":3,"opacity":0},"bogus":{}}}"#,
        )
        .unwrap();
        c = c.bounded();
        assert_eq!((c.overlay_corner, c.overlay_names), (3, 2));
        assert_eq!(c.overlay_key, "Shift+Backquote");
        assert_eq!(c.widget("voice").x, 1.);
        assert_eq!(c.widget("voice").opacity, 0.2);
        assert!(!c.overlay_widgets.contains_key("bogus"));
    }
}
