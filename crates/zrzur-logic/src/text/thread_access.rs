//! Port of `components/app/interface/channels/threadAccess.ts`: what someone
//! can do with threads and forum posts here. The server decides
//! (threads.rs); this only keeps the app from offering what it would refuse.

/// `ThreadAccess`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadAccess {
    Allowed,
    /// the server has the feature off; existing content is read-only for
    /// everyone, the owner too (`"switched-off"`)
    SwitchedOff,
    /// a permission on the channel doesn't let this person (`"no-permission"`)
    NoPermission,
}

/// `ThreadChannel` (with `isThread`): the parts of a channel this looks at.
/// `have_permission` is the SDK's `channel.havePermission(...names)`: true
/// when every named permission is held.
pub struct ThreadChannel<'a> {
    pub is_forum: bool,
    pub is_thread: bool,
    /// the parent channel's `isForum` (a thread's parent), if any
    pub parent_is_forum: Option<bool>,
    /// `server.threadsDisabled`
    pub threads_disabled: bool,
    /// `server.forumsDisabled`
    pub forums_disabled: bool,
    pub have_permission: &'a dyn Fn(&[&str]) -> bool,
}

fn is_switched_off(channel: &ThreadChannel<'_>, forum: bool) -> bool {
    if forum {
        channel.forums_disabled
    } else {
        channel.threads_disabled
    }
}

/// `startAccess`: starting a thread in a text channel, or a post in a forum.
pub fn start_access(channel: &ThreadChannel<'_>) -> ThreadAccess {
    if is_switched_off(channel, channel.is_forum) {
        return ThreadAccess::SwitchedOff;
    }
    let kind = if channel.is_forum {
        "CreateForumPosts"
    } else {
        "CreateThreads"
    };
    if (channel.have_permission)(&["SendMessage", kind]) {
        ThreadAccess::Allowed
    } else {
        ThreadAccess::NoPermission
    }
}

/// `writeAccess`: writing in a thread or forum post; `channel` is the thread.
pub fn write_access(channel: &ThreadChannel<'_>) -> ThreadAccess {
    if is_switched_off(channel, channel.parent_is_forum.unwrap_or(false)) {
        return ThreadAccess::SwitchedOff;
    }
    if (channel.have_permission)(&["SendMessage", "SendMessageInThreads"]) {
        ThreadAccess::Allowed
    } else {
        ThreadAccess::NoPermission
    }
}

/// `canSend`: sending or editing a message here, in a thread or a channel.
pub fn can_send(channel: &ThreadChannel<'_>) -> bool {
    if channel.is_thread {
        write_access(channel) == ThreadAccess::Allowed
    } else {
        (channel.have_permission)(&["SendMessage"])
    }
}

/// `threadIsReadOnly`: a thread or post whose feature is off takes no
/// reactions either.
pub fn thread_is_read_only(channel: &ThreadChannel<'_>) -> bool {
    channel.is_thread && write_access(channel) == ThreadAccess::SwitchedOff
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Opts {
        forum: bool,
        in_forum: bool,
        threads_disabled: bool,
        forums_disabled: bool,
        thread: bool,
    }

    fn check(held: &[&str], o: Opts, f: impl Fn(&ThreadChannel<'_>)) {
        let has = |wanted: &[&str]| wanted.iter().all(|w| held.contains(w));
        let c = ThreadChannel {
            is_forum: o.forum,
            is_thread: o.thread,
            parent_is_forum: Some(o.in_forum),
            threads_disabled: o.threads_disabled,
            forums_disabled: o.forums_disabled,
            have_permission: &has,
        };
        f(&c)
    }

    #[test]
    fn can_send_plain_channel() {
        check(&["SendMessage"], Opts::default(), |c| assert!(can_send(c)));
        check(&[], Opts::default(), |c| assert!(!can_send(c)));
    }

    #[test]
    fn can_send_thread_rules() {
        let t = || Opts {
            thread: true,
            ..Default::default()
        };
        check(&["SendMessage", "SendMessageInThreads"], t(), |c| {
            assert!(can_send(c))
        });
        check(&["SendMessage"], t(), |c| assert!(!can_send(c)));
        check(
            &["SendMessage", "SendMessageInThreads"],
            Opts {
                thread: true,
                threads_disabled: true,
                ..Default::default()
            },
            |c| {
                assert!(!can_send(c));
                assert!(thread_is_read_only(c));
            },
        );
    }

    #[test]
    fn start_needs_both_permissions() {
        use ThreadAccess::*;
        let forum = || Opts {
            forum: true,
            ..Default::default()
        };
        check(&["SendMessage", "CreateThreads"], Opts::default(), |c| {
            assert_eq!(start_access(c), Allowed)
        });
        check(&["CreateThreads"], Opts::default(), |c| {
            assert_eq!(start_access(c), NoPermission)
        });
        check(&["SendMessage", "CreateForumPosts"], Opts::default(), |c| {
            assert_eq!(start_access(c), NoPermission)
        });
        check(&["SendMessage", "CreateForumPosts"], forum(), |c| {
            assert_eq!(start_access(c), Allowed)
        });
        check(&["SendMessage", "CreateThreads"], forum(), |c| {
            assert_eq!(start_access(c), NoPermission)
        });
    }

    #[test]
    fn each_switch_covers_its_feature() {
        use ThreadAccess::*;
        let all = ["SendMessage", "CreateThreads", "CreateForumPosts"];
        check(
            &all,
            Opts {
                threads_disabled: true,
                ..Default::default()
            },
            |c| assert_eq!(start_access(c), SwitchedOff),
        );
        check(
            &all,
            Opts {
                forum: true,
                threads_disabled: true,
                ..Default::default()
            },
            |c| assert_eq!(start_access(c), Allowed),
        );
        check(
            &all,
            Opts {
                forum: true,
                forums_disabled: true,
                ..Default::default()
            },
            |c| assert_eq!(start_access(c), SwitchedOff),
        );
        check(
            &all,
            Opts {
                forums_disabled: true,
                ..Default::default()
            },
            |c| assert_eq!(start_access(c), Allowed),
        );
    }

    #[test]
    fn write_access_cases() {
        use ThreadAccess::*;
        let all = ["SendMessage", "SendMessageInThreads"];
        check(&all, Opts::default(), |c| {
            assert_eq!(write_access(c), Allowed)
        });
        check(&["SendMessage"], Opts::default(), |c| {
            assert_eq!(write_access(c), NoPermission)
        });
        check(&["SendMessageInThreads"], Opts::default(), |c| {
            assert_eq!(write_access(c), NoPermission)
        });
        check(
            &all,
            Opts {
                in_forum: true,
                forums_disabled: true,
                ..Default::default()
            },
            |c| assert_eq!(write_access(c), SwitchedOff),
        );
        check(
            &all,
            Opts {
                in_forum: true,
                threads_disabled: true,
                ..Default::default()
            },
            |c| assert_eq!(write_access(c), Allowed),
        );
        check(
            &all,
            Opts {
                threads_disabled: true,
                ..Default::default()
            },
            |c| assert_eq!(write_access(c), SwitchedOff),
        );
        check(
            &all,
            Opts {
                forums_disabled: true,
                ..Default::default()
            },
            |c| assert_eq!(write_access(c), Allowed),
        );
    }
}
