//! Port of `components/app/interface/saved/inboxView.ts`: the box that holds
//! the mentions, the saved messages and the reminders: whether it is open
//! and which list it shows.

/// `InboxView`: what the box shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InboxView {
    #[default]
    Mentions,
    Saved,
    Reminders,
}

impl InboxView {
    /// The web's id: "mentions", "saved", "reminders".
    pub fn id(self) -> &'static str {
        match self {
            Self::Mentions => "mentions",
            Self::Saved => "saved",
            Self::Reminders => "reminders",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "mentions" => Some(Self::Mentions),
            "saved" => Some(Self::Saved),
            "reminders" => Some(Self::Reminders),
            _ => None,
        }
    }
}

/// The module's two signals: open (false) and view ("mentions").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inbox {
    /// `inboxOpen`
    pub open: bool,
    /// `inboxView`
    pub view: InboxView,
}

impl Inbox {
    /// `openInbox`: open the box on one of its lists.
    pub fn open_on(&mut self, next: InboxView) {
        self.view = next;
        self.open = true;
    }

    /// `setInboxView`
    pub fn set_view(&mut self, view: InboxView) {
        self.view = view;
    }

    /// `closeInbox`
    pub fn close(&mut self) {
        self.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_on_a_list_and_closes() {
        let mut inbox = Inbox::default();
        assert!(!inbox.open);
        assert_eq!(inbox.view, InboxView::Mentions);
        inbox.open_on(InboxView::Saved);
        assert!(inbox.open);
        assert_eq!(inbox.view.id(), "saved");
        inbox.close();
        assert!(!inbox.open);
        assert_eq!(inbox.view, InboxView::Saved);
        assert_eq!(InboxView::from_id("reminders"), Some(InboxView::Reminders));
        assert_eq!(InboxView::from_id("x"), None);
    }
}
