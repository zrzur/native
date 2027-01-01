//! The overlay's settings, as the desktop app keeps them (`config.rs`
//! `overlay*` keys and `overlay::Widgets`), in `overlay.json` next to the
//! native app's other files. Every value is bounded when read.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The widgets, in the order they are drawn
pub const WIDGETS: [&str; 7] = [
    "voice",
    "notifications",
    "activity",
    "chat",
    "video",
    "streams",
    "bar",
];

/// A game the overlay stays away from
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OffGame {
    pub id: String,
    pub name: String,
}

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
    /// `x` is its right edge (it was left on the right half of the screen)
    pub end: bool,
    /// `y` is its bottom edge
    pub up: bool,
}

impl Widget {
    pub fn default_of(name: &str) -> Self {
        // who speaks and new messages stay over the game, like Discord's
        Widget {
            x: -1.,
            y: -1.,
            pinned: matches!(name, "voice" | "notifications"),
            size: 0,
            opacity: 1.,
            end: false,
            up: false,
        }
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
    /// A message over the game can be clicked while the overlay is closed
    /// (only while the game shows its mouse pointer)
    pub overlay_click: bool,
    /// Games without the overlay
    pub overlay_off_games: Vec<OffGame>,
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
            overlay_click: true,
            overlay_off_games: Vec::new(),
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
        self.overlay_widgets
            .retain(|k, _| WIDGETS.contains(&k.as_str()));
        for w in self.overlay_widgets.values_mut() {
            let place = |n: f32| {
                if n.is_finite() && n >= 0. {
                    n.min(1.)
                } else {
                    -1.
                }
            };
            w.x = place(w.x);
            w.y = place(w.y);
            w.size = w.size.min(1);
            w.opacity = if w.opacity.is_finite() {
                w.opacity.clamp(0.2, 1.)
            } else {
                1.
            };
        }
        // the call's bar is there only while the overlay is open
        if let Some(bar) = self.overlay_widgets.get_mut("bar") {
            bar.pinned = false;
        }
        self.overlay_off_games.retain(|g| !g.id.is_empty());
        self.overlay_off_games.truncate(200);
        self
    }

    /// The overlay is off for this game
    pub fn game_off(&self, id: &str) -> bool {
        self.overlay_off_games.iter().any(|g| g.id == id)
    }

    pub fn set_game(&mut self, id: &str, name: &str, on: bool) {
        self.overlay_off_games.retain(|g| g.id != id);
        if !on {
            self.overlay_off_games.push(OffGame {
                id: id.to_owned(),
                name: name.to_owned(),
            });
        }
    }

    pub fn widget(&self, name: &str) -> Widget {
        self.overlay_widgets
            .get(name)
            .cloned()
            .unwrap_or_else(|| Widget::default_of(name))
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
                w.end = false;
                w.up = false;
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
    /// It keeps its right edge (and mirrors: faces along the screen's edge)
    pub end: bool,
    /// It keeps its bottom edge
    pub up: bool,
}

/// The label strip over each widget while open
pub const HEAD: f32 = 28.;
const MARGIN: f32 = 16.;
/// The call's bar
pub const BAR: (f32, f32) = (520., 104.);

/// This near, a held widget goes to a line
const SNAP: f32 = 7.;

/// A held widget along one axis: near the screen's margin or middle, or an
/// edge of another widget, it goes there. Its new place and the line.
pub fn snap(pos: f32, size: f32, screen: f32, others: &[(f32, f32)]) -> Option<(f32, f32)> {
    let mut edges = vec![MARGIN, screen - MARGIN];
    edges.extend(others.iter().flat_map(|(a, len)| [*a, *a + *len]));
    edges
        .into_iter()
        .flat_map(|line| [(line, line), (line - size, line)])
        .chain([(screen / 2. - size / 2., screen / 2.)])
        .filter(|(to, _)| (to - pos).abs() <= SNAP && *to >= 0. && to + size <= screen)
        .min_by(|a, b| (a.0 - pos).abs().total_cmp(&(b.0 - pos).abs()))
}

/// A widget's usual size (the overlay page's widths)
pub fn size_of(name: &str, c: &OverlayConfig, screen_h: f32) -> (f32, f32) {
    let big = c.widget(name).size == 1;
    match name {
        "voice" => {
            let pic = if c.overlay_big_avatars { 32. } else { 24. };
            (if big { 320. } else { 270. }, HEAD + 8. * (pic + 4.) + 10.)
        }
        "notifications" => (324., HEAD + 3. * 78. + 10.),
        "activity" => (324., HEAD + 100.),
        "bar" => BAR,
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

/// A screen without room for four columns (a laptop at 150 %): the chat goes
/// under the shared screen
fn narrow(w: f32) -> bool {
    w < 270. + 324. + 390. + 330. + 5. * MARGIN
}
/// Where the chat starts on a [`narrow`] screen
const CHAT_UNDER: f32 = 78. + HEAD + 180. + 10. + MARGIN;

/// How tall the chat's messages and field are, without the head
pub fn chat_height(w: f32, h: f32) -> f32 {
    let usual = (520f32).min(h * 0.62);
    if narrow(w) {
        usual.min(h - CHAT_UNDER - HEAD - 10. - MARGIN).max(240.)
    } else {
        usual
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
#[cfg(test)]
pub fn places(c: &OverlayConfig, w: f32, h: f32) -> Vec<(&'static str, Rect)> {
    places_with(c, w, h, &BTreeMap::new())
}

/// [`places`] with the size each widget really has on screen (`real`): one
/// dragged to an edge stays there, whatever room its usual size asks for.
pub fn places_with(
    c: &OverlayConfig,
    w: f32,
    h: f32,
    real: &BTreeMap<&'static str, (f32, f32)>,
) -> Vec<(&'static str, Rect)> {
    // a widget on the right half keeps its right edge and one on the lower
    // half its bottom edge, however wide or tall it is just now: it stays
    // where it is, in every language
    let at = |name: &'static str, (ux, uend): (f32, bool), (uy, uup): (f32, bool)| {
        let (ww, wh) = real
            .get(name)
            .copied()
            .unwrap_or_else(|| size_of(name, c, h));
        let saved = c.widget(name);
        let (x, end, y, up) = if saved.x >= 0. && saved.y >= 0. {
            (saved.x * w, saved.end, saved.y * h, saved.up)
        } else {
            (ux, uend, uy, uup)
        };
        let x = if end { x - ww } else { x };
        let y = if up { y - wh } else { y };
        Rect {
            x: x.clamp(0., (w - ww).max(0.)),
            y: y.clamp(0., (h - wh).max(0.)),
            w: ww,
            h: wh,
            end,
            up,
        }
    };
    // from the left, or by the edge it keeps on the right
    let across = |x: f32, width: f32, end: bool| if end { (x + width, true) } else { (x, false) };
    let right = c.overlay_corner == 1 || c.overlay_corner == 3;
    let bottom = c.overlay_corner >= 2;
    let (vw, vh) = size_of("voice", c, h);
    let vx = if right { w - vw - MARGIN } else { MARGIN };
    // top right: under the open overlay's way back to the game
    let vy = match (bottom, right) {
        (true, _) => h - vh - MARGIN * 4.,
        (false, true) => 78.,
        (false, false) => 20.,
    };
    let voice = at("voice", across(vx, vw, right), across(vy, vh, bottom));
    let (nw, nh) = size_of("notifications", c, h);
    let nx = if right {
        vx - nw - MARGIN
    } else {
        vx + vw + MARGIN
    };
    // on a narrow screen under the call's bar, not behind it
    let (bar_x, bar_end) = ((w - BAR.0) / 2., (w + BAR.0) / 2.);
    let behind = if right {
        nx < bar_end + MARGIN
    } else {
        nx + nw + MARGIN > bar_x
    };
    let ny = if bottom {
        h - nh - MARGIN * 4.
    } else if behind {
        vy.max(20. + BAR.1 + MARGIN)
    } else {
        vy
    };
    let notes = at(
        "notifications",
        across(nx, nw, right),
        across(ny, nh, bottom),
    );
    let (_, ah) = size_of("activity", c, h);
    let ay = if bottom {
        ny - ah - MARGIN
    } else {
        ny + nh + MARGIN
    };
    let activity = at(
        "activity",
        if right { (nx + nw, true) } else { (nx, false) },
        across(ay, ah, bottom),
    );
    let (cw, ch) = size_of("chat", c, h);
    let chat = if narrow(w) {
        at(
            "chat",
            across(if right { MARGIN } else { w - cw - MARGIN }, cw, !right),
            (CHAT_UNDER, false),
        )
    } else {
        let cx = if right {
            nx - cw - MARGIN
        } else {
            nx + nw + MARGIN
        };
        at("chat", across(cx, cw, right), ((h - ch) / 2., false))
    };
    // cameras under the voice list's usual room, shared screens on the other side
    let video = at(
        "video",
        if right {
            (w - MARGIN, true)
        } else {
            (vx, false)
        },
        (
            match (bottom, right) {
                // under the way back to the game
                (true, true) => 78.,
                (true, false) => 20.,
                _ => vy + vh + MARGIN,
            },
            false,
        ),
    );
    let (sw, _) = size_of("streams", c, h);
    let streams = at(
        "streams",
        across(if right { MARGIN } else { w - sw - MARGIN }, sw, !right),
        (78., false),
    );
    // the call's bar: top middle, over the game's own middle
    let bar = at("bar", (bar_x, false), (20., false));
    vec![
        ("voice", voice),
        ("notifications", notes),
        ("activity", activity),
        ("chat", chat),
        ("video", video),
        ("streams", streams),
        ("bar", bar),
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
            let c = OverlayConfig {
                overlay_corner: corner,
                ..Default::default()
            };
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
        let r = places(&c, 2000., 1000.)
            .into_iter()
            .find(|(n, _)| *n == "chat")
            .unwrap()
            .1;
        assert_eq!((r.x, r.y), (1000., 250.));
        c.moved_back(&["chat"]);
        assert_eq!(c.widget("chat").x, -1.);
    }

    #[test]
    fn a_small_widget_reaches_the_bottom_edge() {
        let mut c = OverlayConfig::default();
        c.change_widget("voice", |w| {
            w.x = 0.9;
            w.y = 0.95;
        });
        let real = BTreeMap::from([("voice", (120., 60.))]);
        let r = places_with(&c, 1920., 1080., &real)
            .into_iter()
            .find(|(n, _)| *n == "voice")
            .unwrap()
            .1;
        assert_eq!((r.x, r.y), (1728., 1020.));
        assert!(inside(r, 1920., 1080.));
    }

    #[test]
    fn a_widget_keeps_its_edge_however_wide_it_is() {
        let mut c = OverlayConfig::default();
        c.change_widget("voice", |w| {
            w.x = 0.9;
            w.y = 0.8;
            w.end = true;
            w.up = true;
        });
        for size in [(90., 60.), (240., 200.)] {
            let r = places_with(&c, 1000., 1000., &BTreeMap::from([("voice", size)]))
                .into_iter()
                .find(|(n, _)| *n == "voice")
                .unwrap()
                .1;
            assert_eq!((r.x + r.w, r.y + r.h), (900., 800.));
        }
        // its own place in a right-hand corner too
        c.moved_back(&["voice"]);
        c.overlay_corner = 3;
        for size in [(90., 60.), (240., 200.)] {
            let r = places_with(&c, 1000., 1000., &BTreeMap::from([("voice", size)]))
                .into_iter()
                .find(|(n, _)| *n == "voice")
                .unwrap()
                .1;
            assert!(r.end && r.up);
            assert_eq!(
                (r.x + r.w, r.y + r.h),
                (1000. - MARGIN, 1000. - MARGIN * 4.)
            );
        }
    }

    #[test]
    fn messages_are_never_behind_the_bar() {
        for corner in [0, 1] {
            let c = OverlayConfig {
                overlay_corner: corner,
                ..Default::default()
            };
            for w in [1280., 1366., 1600., 1920., 2560., 3840.] {
                let all = places(&c, w, w * 9. / 16.);
                let of = |name: &str| all.iter().find(|(n, _)| *n == name).unwrap().1;
                let (bar, notes) = (of("bar"), of("notifications"));
                let apart = notes.x + notes.w <= bar.x
                    || notes.x >= bar.x + bar.w
                    || notes.y >= bar.y + bar.h;
                assert!(apart, "{corner} {w}: {notes:?} {bar:?}");
            }
        }
    }

    #[test]
    fn a_held_widget_goes_to_a_near_line() {
        // the margin, the middle, another widget's edge; else where it is
        assert_eq!(snap(20., 100., 1000., &[]), Some((16., 16.)));
        assert_eq!(snap(447., 100., 1000., &[]), Some((450., 500.)));
        assert_eq!(snap(303., 100., 1000., &[(300., 50.)]), Some((300., 300.)));
        assert_eq!(snap(200., 100., 1000., &[(600., 50.)]), None);
        assert_eq!(snap(881., 100., 1000., &[]), Some((884., 984.)));
    }

    #[test]
    fn a_game_is_turned_off_and_on_again() {
        let mut c = OverlayConfig::default();
        c.set_game("overwatch", "Overwatch 2", false);
        c.set_game("overwatch", "Overwatch 2", false);
        assert!(c.game_off("overwatch") && c.overlay_off_games.len() == 1);
        assert!(!c.game_off("other"));
        c.set_game("overwatch", "Overwatch 2", true);
        assert!(!c.game_off("overwatch"));
    }

    #[test]
    fn the_bar_is_never_pinned_and_old_files_still_open() {
        let c: OverlayConfig =
            serde_json::from_str(r#"{"overlay":true,"overlayWidgets":{"bar":{"pinned":true}}}"#)
                .unwrap();
        let c = c.bounded();
        assert!(c.overlay && c.overlay_click && !c.widget("bar").pinned);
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
