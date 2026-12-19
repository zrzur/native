//! Which message the pointer is over, for the hover background and the action
//! toolbar (`Container.tsx` uses CSS `:hover`, which includes the toolbar even
//! where it sticks out above the row).
//!
//! The chat view used to set its hovered message when a row reported "hovered"
//! and only clear it when the pointer reached the composer, so the lighter box
//! stayed on the last message after the pointer went to a divider, the member
//! list, another window or out of the app. Rows and the toolbar now report both
//! edges here; the chat view clears its hovered message once neither holds the
//! pointer ([`HoverTrack::is_out`], checked after the whole event so that moving
//! from a row onto its own toolbar, or from one row to the next, never blinks).

#[derive(Default, Debug)]
pub struct HoverTrack {
    /// The row that last reported the pointer entering and has not reported it leaving.
    row: Option<String>,
    /// The pointer is over the hovered message's toolbar.
    bar: bool,
}

impl HoverTrack {
    /// A row's `on_hover` edge.
    pub fn row(&mut self, id: &str, inside: bool) {
        if inside {
            self.row = Some(id.to_owned());
        } else if self.row.as_deref() == Some(id) {
            self.row = None;
        }
    }

    /// The toolbar's `on_hover` edge.
    pub fn bar(&mut self, inside: bool) {
        self.bar = inside;
    }

    /// The pointer is over no message and no toolbar.
    pub fn is_out(&self) -> bool {
        self.row.is_none() && !self.bar
    }

    /// Forget everything (channel switch).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::HoverTrack;

    #[test]
    fn leaving_a_row_clears() {
        let mut h = HoverTrack::default();
        h.row("a", true);
        assert!(!h.is_out());
        h.row("a", false);
        assert!(h.is_out());
    }

    #[test]
    fn row_to_row_in_either_order_stays_in() {
        let mut h = HoverTrack::default();
        h.row("a", true);
        h.row("b", true);
        h.row("a", false);
        assert!(!h.is_out());

        let mut h = HoverTrack::default();
        h.row("a", true);
        h.row("a", false);
        h.row("b", true);
        assert!(!h.is_out());
    }

    #[test]
    fn row_onto_its_toolbar_stays_in_until_the_toolbar_is_left() {
        let mut h = HoverTrack::default();
        h.row("a", true);
        h.bar(true);
        h.row("a", false);
        assert!(!h.is_out());
        h.bar(false);
        assert!(h.is_out());
    }

    #[test]
    fn window_leave_clears_everything() {
        // GPUI sends every hovered element `false` when the pointer leaves the window.
        let mut h = HoverTrack::default();
        h.row("a", true);
        h.bar(true);
        h.bar(false);
        h.row("a", false);
        assert!(h.is_out());
    }
}
