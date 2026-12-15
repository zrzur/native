//! `components/keybinds/announce.ts`: one polite live region for what a
//! keyboard shortcut did out of sight ("Copied", "Replying to ..."), so
//! screen readers hear it.
//!
//! The DOM region is the app's job (GPUI's accessibility layer); what stays
//! is the rule: the text is cleared first and set again after
//! [`ANNOUNCE_DELAY_MS`], so the same words repeat. [`Announcer`] holds that
//! state; the app reads [`Announcer::text`] into its live region.

/// The wait between clearing the region and writing the new text.
pub const ANNOUNCE_DELAY_MS: i64 = 50;

/// The live region's text (`role="status"`, `aria-live="polite"`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Announcer {
    text: String,
    pending: Option<(String, i64)>,
}

impl Announcer {
    pub fn new() -> Self {
        Self::default()
    }

    /// `announce(text)`: clears the region now; the text shows at
    /// `now_ms + ANNOUNCE_DELAY_MS` (see [`Self::tick`]).
    pub fn announce(&mut self, text: impl Into<String>, now_ms: i64) {
        self.text.clear();
        self.pending = Some((text.into(), now_ms + ANNOUNCE_DELAY_MS));
    }

    /// Writes a pending text once its time came. Returns whether it changed.
    pub fn tick(&mut self, now_ms: i64) -> bool {
        match &self.pending {
            Some((_, at)) if now_ms >= *at => {
                let (text, _) = self.pending.take().unwrap_or_default();
                self.text = text;
                true
            }
            _ => false,
        }
    }

    /// When the next [`Self::tick`] has work, if any.
    pub fn due_at(&self) -> Option<i64> {
        self.pending.as_ref().map(|(_, at)| *at)
    }

    /// The region's text now.
    pub fn text(&self) -> &str {
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clears_first_then_writes() {
        let mut a = Announcer::new();
        a.announce("Copied", 1000);
        assert_eq!(a.text(), "");
        assert!(!a.tick(1020));
        assert!(a.tick(1050));
        assert_eq!(a.text(), "Copied");
        // the same words again: cleared, then said again
        a.announce("Copied", 2000);
        assert_eq!(a.text(), "");
        assert_eq!(a.due_at(), Some(2050));
        a.tick(2050);
        assert_eq!(a.text(), "Copied");
    }
}
