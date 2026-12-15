//! Port of `components/app/interface/channels/text/activeComposer.ts`: which
//! message box is "yours" right now.
//!
//! Several message boxes can be on screen at once (a channel and its thread,
//! split view, Screen layout parts). Typing, pasting, dropping a file, a
//! reply, a mention: each goes to one box. That box is the one used last, or
//! the box of the area (`data-composer-scope`) you are working in. The same
//! channel open twice shares one draft; the box used last of that channel
//! ([`Composers::channel_writer`]) edits it.
//!
//! The web finds places in the DOM; here the app says where an event
//! happened with a [`Place`] (the box it is in, the innermost area it is in).
//! The web module's signals become one [`Composers`] value the app owns; the
//! web's `listen()` (pointerdown/focusin) becomes the app calling
//! [`Composers::note_place`] on a press or focus.

use std::collections::HashMap;

/// `COMPOSER_SCOPE`: marks the area a box belongs to.
pub const COMPOSER_SCOPE: &str = "data-composer-scope";

/// `ComposerBox`: a message box on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposerBox {
    /// its own key, unique per box
    pub key: String,
    /// the channel it writes to now (the box stays when it changes)
    pub channel_id: String,
    /// whether its root element is on screen (`root` set)
    pub has_root: bool,
    /// the innermost area its root is in (`root.closest(scope)`), if any
    pub scope: Option<String>,
}

/// Where an event happened, as the DOM would say: the box whose root holds
/// it, and the innermost area around it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// the box whose root contains the place (`b.root.contains(node)`)
    pub in_box: Option<String>,
    /// the innermost area (`closest([data-composer-scope])`)
    pub scope: Option<String>,
}

/// The web module's state: the boxes, the box used last, and the box used
/// last per channel.
#[derive(Clone, Debug, Default)]
pub struct Composers {
    boxes: Vec<ComposerBox>,
    used_key: Option<String>,
    used_by_channel: HashMap<String, String>,
    /// the channel the page shows (the web reads it from the address)
    shown: Option<String>,
}

impl Composers {
    pub fn new() -> Self {
        Self::default()
    }

    /// `registerComposer`: a box appeared (replacing one with the same key).
    /// Remove it with [`Composers::unregister`].
    pub fn register(&mut self, b: ComposerBox) {
        self.boxes.retain(|x| x.key != b.key);
        self.boxes.push(b);
    }

    /// The remover `registerComposer` returns.
    pub fn unregister(&mut self, key: &str) {
        self.boxes.retain(|b| b.key != key);
        if self.used_key.as_deref() == Some(key) {
            self.used_key = None;
        }
    }

    /// `setComposerRoot`: the box's root is on screen (in `scope`) or not.
    pub fn set_root(&mut self, key: &str, on_screen: bool, scope: Option<String>) {
        if let Some(b) = self.boxes.iter_mut().find(|b| b.key == key) {
            b.has_root = on_screen;
            b.scope = if on_screen { scope } else { None };
        }
    }

    /// The box now writes to another channel (`channelId()` read again).
    pub fn set_channel(&mut self, key: &str, channel_id: &str) {
        if let Some(b) = self.boxes.iter_mut().find(|b| b.key == key) {
            b.channel_id = channel_id.to_string();
        }
    }

    /// The channel the page shows (`shownChannel()`), from the route.
    pub fn set_shown_channel(&mut self, channel_id: Option<String>) {
        self.shown = channel_id;
    }

    /// `noteComposerUse`: this box was used (focused, clicked, typed in).
    pub fn note_use(&mut self, key: &str) {
        let Some(b) = self.boxes.iter().find(|b| b.key == key) else {
            return;
        };
        let channel = b.channel_id.clone();
        self.used_key = Some(key.to_string());
        self.used_by_channel.insert(channel, key.to_string());
    }

    /// The web's `listen()`: a press or focus at `place` notes its box.
    pub fn note_place(&mut self, place: &Place) {
        if let Some(key) = self.composer_at(Some(place)) {
            self.note_use(&key);
        }
    }

    /// `channelWriter`: the box that writes for a channel: the one used last
    /// of that channel, else the first that appeared.
    pub fn channel_writer(&self, channel_id: &str) -> Option<String> {
        let of: Vec<&ComposerBox> = self
            .boxes
            .iter()
            .filter(|b| b.channel_id == channel_id)
            .collect();
        let first = of.first()?;
        let used = self.used_by_channel.get(channel_id);
        Some(
            of.iter()
                .find(|b| Some(&b.key) == used)
                .unwrap_or(first)
                .key
                .clone(),
        )
    }

    fn writes(&self, b: &ComposerBox) -> bool {
        self.channel_writer(&b.channel_id).as_deref() == Some(b.key.as_str())
    }

    /// `activeComposer`: the box used last, else the box of the channel on
    /// the page, else the first (only boxes that write count).
    pub fn active(&self) -> Option<String> {
        let list: Vec<&ComposerBox> = self.boxes.iter().filter(|b| self.writes(b)).collect();
        if let Some(used) = &self.used_key {
            if let Some(b) = list.iter().find(|b| &b.key == used) {
                return Some(b.key.clone());
            }
        }
        list.iter()
            .find(|b| Some(&b.channel_id) == self.shown.as_ref())
            .or(list.first())
            .map(|b| b.key.clone())
    }

    /// `composerAt`: the box an event at this place belongs to: the box it
    /// is in, else the box of the same area (used last there, else the
    /// first), else none.
    pub fn composer_at(&self, place: Option<&Place>) -> Option<String> {
        let place = place?;
        if let Some(own) = &place.in_box {
            if self.boxes.iter().any(|b| b.has_root && &b.key == own) {
                return Some(own.clone());
            }
        }
        let scope = place.scope.as_ref()?;
        let in_scope: Vec<&ComposerBox> = self
            .boxes
            .iter()
            .filter(|b| b.has_root && b.scope.as_ref() == Some(scope))
            .collect();
        in_scope
            .iter()
            .find(|b| Some(&b.key) == self.used_key.as_ref())
            .or(in_scope.first())
            .map(|b| b.key.clone())
    }

    /// `eventIsFor`: whether an event is for this box: the box of the place
    /// it happened in, else the active box. `None`: the page itself (no
    /// target, or the body).
    pub fn event_is_for(&self, key: &str, place: Option<&Place>) -> bool {
        let at = self.composer_at(place);
        at.or_else(|| self.active()).as_deref() == Some(key)
    }

    /// `resetComposers`: forget every box (tests, sign-out).
    pub fn reset(&mut self) {
        self.boxes.clear();
        self.used_key = None;
        self.used_by_channel.clear();
    }

    /// `inActiveArea`: whether something in area `scope` is in the area in
    /// use. `element_on_screen: false` is the web's `!element`. Outside every
    /// area, or with no active box on screen, it always is.
    pub fn in_active_area(&self, element_on_screen: bool, scope: Option<&str>) -> bool {
        if !element_on_screen {
            return false;
        }
        let Some(own) = scope else { return true };
        let active = self.active();
        let Some(b) = self
            .boxes
            .iter()
            .find(|b| Some(&b.key) == active.as_ref() && b.has_root)
        else {
            return true;
        };
        b.scope.as_deref() == Some(own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two areas, each with a message box, like `twoAreas()` of the web test.
    fn two_areas(top: &str, bottom: &str) -> Composers {
        let mut c = Composers::new();
        for (key, channel) in [("top", top), ("bottom", bottom)] {
            c.register(ComposerBox {
                key: key.into(),
                channel_id: channel.into(),
                has_root: false,
                scope: None,
            });
            c.set_root(key, true, Some(key.into()));
        }
        c
    }
    /// the area's message list (outside the box)
    fn list(area: &str) -> Place {
        Place {
            in_box: None,
            scope: Some(area.into()),
        }
    }
    /// the box's editor
    fn editor(area: &str) -> Place {
        Place {
            in_box: Some(area.into()),
            scope: Some(area.into()),
        }
    }

    #[test]
    fn the_one_you_click_or_focus() {
        let mut c = two_areas("A", "B");
        assert_eq!(c.active().as_deref(), Some("top"));
        c.note_place(&list("bottom"));
        assert_eq!(c.active().as_deref(), Some("bottom"));
        c.note_place(&editor("top"));
        assert_eq!(c.active().as_deref(), Some("top"));
    }

    #[test]
    fn event_belongs_to_its_place() {
        let mut c = two_areas("A", "B");
        c.note_use("top");
        assert_eq!(
            c.composer_at(Some(&list("bottom"))).as_deref(),
            Some("bottom")
        );
        assert!(c.event_is_for("bottom", Some(&editor("bottom"))));
        assert!(!c.event_is_for("top", Some(&editor("bottom"))));
        assert!(c.event_is_for("top", None));
        assert!(!c.event_is_for("bottom", None));
    }

    #[test]
    fn same_channel_twice() {
        let mut c = two_areas("A", "A");
        assert_eq!(c.channel_writer("A").as_deref(), Some("top"));
        assert_eq!(
            c.composer_at(Some(&list("bottom"))).as_deref(),
            Some("bottom")
        );
        assert_eq!(
            c.composer_at(Some(&editor("bottom"))).as_deref(),
            Some("bottom")
        );
        c.note_use("bottom");
        assert_eq!(c.channel_writer("A").as_deref(), Some("bottom"));
        assert_eq!(c.active().as_deref(), Some("bottom"));
    }

    #[test]
    fn a_box_that_goes_is_forgotten() {
        let mut c = two_areas("A", "B");
        c.note_use("bottom");
        c.unregister("top");
        c.unregister("bottom");
        assert_eq!(c.active(), None);
        assert_eq!(c.channel_writer("B"), None);
    }

    #[test]
    fn page_wide_keys_in_area_in_use() {
        let mut c = two_areas("A", "B");
        c.note_use("bottom");
        assert!(c.in_active_area(true, Some("bottom")));
        assert!(!c.in_active_area(true, Some("top")));
        assert!(c.in_active_area(true, None));
        assert!(!c.in_active_area(false, None));
    }

    #[test]
    fn shown_channel_wins_before_any_use() {
        let mut c = two_areas("A", "B");
        c.set_shown_channel(Some("B".into()));
        assert_eq!(c.active().as_deref(), Some("bottom"));
        c.reset();
        assert_eq!(c.active(), None);
    }
}
