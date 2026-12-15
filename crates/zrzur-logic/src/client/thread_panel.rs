//! Port of `components/client/threadPanel.ts`.
//!
//! The thread open beside its channel on desktop: the channel stays where it is and the thread
//! sits in a panel at its side. Phones and tablets open a thread as its own page instead.

/// The thread open beside a channel (`ThreadBeside`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadBeside {
    /// The channel the thread belongs to
    pub parent_id: String,
    /// The thread
    pub thread_id: String,
}

/// What [`ThreadPanel::show_thread`] did
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShowThread {
    /// Opened beside its channel
    Beside,
    /// Go to this path (`/server/:server/channel/:thread`)
    Navigate(String),
}

/// The web's `threadBeside` signal
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadPanel {
    open: Option<ThreadBeside>,
}

impl ThreadPanel {
    /// What is open, if anything
    pub fn open(&self) -> Option<&ThreadBeside> {
        self.open.as_ref()
    }

    /// `threadBesideOf`: the thread open beside `parent_id`, if any
    pub fn thread_beside_of(&self, parent_id: &str) -> Option<&str> {
        self.open
            .as_ref()
            .filter(|open| open.parent_id == parent_id)
            .map(|open| open.thread_id.as_str())
    }

    /// `openThreadBeside`: open a thread beside its channel (replaces one already open)
    pub fn open_thread_beside(&mut self, parent_id: &str, thread_id: &str) {
        self.open = Some(ThreadBeside {
            parent_id: parent_id.to_string(),
            thread_id: thread_id.to_string(),
        });
    }

    /// `showThread`: beside its channel on desktop while that channel is on screen, as its own
    /// page otherwise. The web writes `undefined` into the path when the server is unknown;
    /// this writes `"undefined"` too, to stay 1:1.
    pub fn show_thread(
        &mut self,
        thread_id: &str,
        thread_parent_id: Option<&str>,
        thread_server_id: Option<&str>,
        desktop: bool,
        channel_on_screen: Option<&str>,
    ) -> ShowThread {
        match thread_parent_id {
            Some(parent) if desktop && !parent.is_empty() && channel_on_screen == Some(parent) => {
                self.open_thread_beside(parent, thread_id);
                ShowThread::Beside
            }
            _ => ShowThread::Navigate(format!(
                "/server/{}/channel/{}",
                thread_server_id.unwrap_or("undefined"),
                thread_id
            )),
        }
    }

    /// `closeThreadBeside`: close the thread beside `parent_id` (all of them without an id)
    pub fn close_thread_beside(&mut self, parent_id: Option<&str>) {
        let close = match parent_id {
            None | Some("") => true,
            Some(parent) => self.open.as_ref().is_some_and(|o| o.parent_id == parent),
        };
        if close {
            self.open = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_beside_only_its_channel_on_desktop() {
        let mut panel = ThreadPanel::default();
        assert_eq!(
            panel.show_thread("t1", Some("c1"), Some("s1"), true, Some("c1")),
            ShowThread::Beside
        );
        assert_eq!(panel.thread_beside_of("c1"), Some("t1"));
        assert_eq!(panel.thread_beside_of("c2"), None);
        assert_eq!(
            panel.show_thread("t2", Some("c1"), Some("s1"), false, Some("c1")),
            ShowThread::Navigate("/server/s1/channel/t2".into())
        );
        assert_eq!(
            panel.show_thread("t3", Some("c1"), Some("s1"), true, Some("c9")),
            ShowThread::Navigate("/server/s1/channel/t3".into())
        );
    }

    #[test]
    fn closes_only_for_its_channel_or_all() {
        let mut panel = ThreadPanel::default();
        panel.open_thread_beside("c1", "t1");
        panel.close_thread_beside(Some("c2"));
        assert_eq!(panel.thread_beside_of("c1"), Some("t1"));
        panel.close_thread_beside(Some("c1"));
        assert_eq!(panel.open(), None);
        panel.open_thread_beside("c1", "t1");
        panel.close_thread_beside(None);
        assert_eq!(panel.open(), None);
    }
}
