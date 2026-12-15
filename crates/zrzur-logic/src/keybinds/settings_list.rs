//! The data of the shortcuts screen
//! (`components/app/interface/settings/user/Keybinds.tsx`): the name of each
//! changeable shortcut (`names`, used in clash messages) and the list the
//! screen shows (`groups`), with every text as its msgid (the exact English
//! string the web passes to Lingui). The view is the app's.
//!
//! Key caps in `keys` are written as the web writes them: "Mod" (Ctrl, or ⌘
//! on a Mac), "Shift", "Alt", "Ctrl", key names; turn them into caps with
//! `key_labels::combo_label`. [`KeyCap::Msgid`] caps are translated.

use super::key_labels::key_label;
use super::keymap::ShortcutId;

/// `names[id]`: the shortcut's name, as a msgid.
pub fn shortcut_name(id: ShortcutId) -> &'static str {
    use ShortcutId::*;
    match id {
        ToggleMute => "Mute or unmute",
        ToggleDeafen => "Deafen or undeafen",
        CreatePoll => "Create a poll",
        NavigationChannelUp => "Previous channel",
        NavigationChannelDown => "Next channel",
        NavigationServerUp => "Previous server",
        NavigationServerDown => "Next server",
        ChatMarkServerAsRead => "Mark the server as read",
        OpenEvents => "Open the server's events",
        ToggleStreamer => "Streamer mode on or off",
        ToggleSoundboard => "Open or close the soundboard",
        ViewSaved => "Open saved messages",
        ViewReminders => "Open reminders",
        SaveClip => "Save a voice clip",
        OpenShortcuts => "Show keyboard shortcuts",
        NavigationUnreadUp => "Previous unread channel",
        NavigationUnreadDown => "Next unread channel",
        UploadFile => "Upload a file",
        OpenEmojiPicker => "Open the emoji picker",
        SearchChannel => "Search this channel",
        ViewMentions => "Open your mentions",
        LeaveCall => "Leave the call",
        OpenQuickSwitcher => "Go to a channel, conversation or server",
        TabNew => "New tab",
        TabClose => "Close tab",
        TabNext => "Next tab",
        TabPrevious => "Previous tab",
        TabPin => "Pin or unpin the tab",
        TabSplit => "Open or close split view",
        TabSplitFocus => "Move to the other side of split view",
        TabSwap => "Swap the sides of split view",
        TabReopen => "Reopen the last closed tab",
        TabDuplicate => "Duplicate the tab",
    }
}

/// One key cap of a fixed row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyCap {
    /// Written as is (through `combo_label`): "Mod", "Shift", "Enter", "↑".
    Raw(String),
    /// A translated cap: "Click", "Any letter", "Middle click".
    Msgid(&'static str),
}

fn raw(keys: &[&str]) -> Vec<KeyCap> {
    keys.iter().map(|k| KeyCap::Raw((*k).to_string())).collect()
}

/// A row: fixed keys, or a shortcut the person can change (`id`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// msgid
    pub title: &'static str,
    /// msgid
    pub description: Option<&'static str>,
    /// Fixed keys: each inner list is one combination (shown side by side).
    pub keys: Vec<Vec<KeyCap>>,
    /// A changeable shortcut: its keys come from the keymap.
    pub id: Option<ShortcutId>,
    /// The web shows the talk-key note under this row when the talk key
    /// holds these keys (`talkNote`, "leave_call" and "upload_file").
    pub talk_note: bool,
}

impl Row {
    fn shortcut(id: ShortcutId, title: &'static str) -> Self {
        Self {
            title,
            description: None,
            keys: Vec::new(),
            id: Some(id),
            talk_note: false,
        }
    }
    fn fixed(title: &'static str, keys: Vec<Vec<KeyCap>>) -> Self {
        Self {
            title,
            description: None,
            keys,
            id: None,
            talk_note: false,
        }
    }
    fn desc(mut self, description: &'static str) -> Self {
        self.description = Some(description);
        self
    }
    fn note(mut self) -> Self {
        self.talk_note = true;
        self
    }
}

/// A group of rows under a title (msgid).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

/// What decides the rows that only show sometimes.
#[derive(Clone, Debug, Default)]
pub struct ListOptions {
    /// `window.native`: the desktop app (always true in the native app).
    pub desktop_app: bool,
    /// `savedRemindersEnabled(client())`
    pub saved_reminders: bool,
    /// `desktopPushToTalk() && !gameKeys`: the push-to-talk key's code, for
    /// the "Talk from other apps" row.
    pub talk_toggle_key: Option<String>,
}

/// The msgid of the note `talkNote` shows.
pub const TALK_NOTE: &str = "Your talk key holds these keys while talking from other apps is on.";

/// `groups`: the shortcuts screen's list, in its order. The desktop game
/// binds rows (`gameRows`, only with game keys on) are built by the app
/// from the voice settings and go after "Move the small call card...".
pub fn groups(options: &ListOptions) -> Vec<Group> {
    use ShortcutId::*;
    let click = || vec![KeyCap::Raw("Shift".into()), KeyCap::Msgid("Click")];
    let esc = || vec![raw(&["Esc"])];

    let mut calls = vec![
        Row::shortcut(ToggleMute, "Mute or unmute"),
        Row::shortcut(ToggleDeafen, "Deafen or undeafen"),
        Row::shortcut(LeaveCall, "Leave the call").note(),
        Row::shortcut(ToggleSoundboard, "Open or close the soundboard")
            .desc("During a server call."),
        Row::shortcut(SaveClip, "Save a voice clip").desc("In a voice room where clips are on."),
        Row::fixed("Accept a call", vec![raw(&["Mod", "Shift", "Enter"])]),
        Row::fixed("Decline a call", vec![raw(&["Mod", "Shift", "Backspace"])]),
        Row::fixed(
            "Move the small call card to another corner",
            vec![raw(&["←"]), raw(&["→"]), raw(&["↑"]), raw(&["↓"])],
        )
        .desc("While the card is focused."),
    ];
    if let Some(code) = &options.talk_toggle_key {
        calls.push(
            Row::fixed(
                "Talk from other apps (on or off)",
                vec![vec![
                    KeyCap::Raw("Mod".into()),
                    KeyCap::Raw("Shift".into()),
                    KeyCap::Raw(key_label(code)),
                ]],
            )
            .desc("Desktop app, during a push-to-talk call, once turned on in voice settings."),
        );
    }

    let messages = vec![
        Row::fixed("Send", vec![raw(&["Enter"])]),
        Row::fixed("New line", vec![raw(&["Shift", "Enter"])]),
        Row::fixed("Mention someone", vec![click()]),
        Row::fixed("Mention a role or a channel", vec![click()]),
        Row::fixed("Accept a suggestion", vec![raw(&["Tab"]), raw(&["Enter"])])
            .desc("While names or emoji are suggested."),
        Row::fixed("Bold text", vec![raw(&["Mod", "B"])]),
        Row::fixed("Italic text", vec![raw(&["Mod", "I"])]),
        Row::fixed("Underlined text", vec![raw(&["Mod", "U"])]),
        Row::shortcut(OpenEmojiPicker, "Open the emoji picker"),
        Row::shortcut(UploadFile, "Upload a file").note(),
        Row::fixed("Edit your last message", vec![raw(&["↑"])])
            .desc("When the message box is empty."),
        Row::fixed("Cancel editing", esc()),
        Row::fixed("Cancel a reply", esc()).desc("Also closes the emoji picker."),
        Row::fixed("Start typing", vec![vec![KeyCap::Msgid("Any letter")]])
            .desc("Any letter jumps into the message box."),
        Row::fixed("Jump to the newest message", esc()).desc("Also marks the channel as read."),
        Row::shortcut(ChatMarkServerAsRead, "Mark the server as read"),
        Row::shortcut(SearchChannel, "Search this channel"),
        Row::fixed(
            "Scroll the messages",
            vec![raw(&["Page Up"]), raw(&["Page Down"])],
        ),
        Row::fixed("Move between messages", vec![raw(&["↑"]), raw(&["↓"])])
            .desc("In the message list. The keys below then work on that message."),
        Row::fixed("Reply", vec![raw(&["R"])]),
        Row::fixed("Edit", vec![raw(&["E"])]).desc("Your own message."),
        Row::fixed("Delete", vec![raw(&["Delete"]), raw(&["Shift", "Delete"])])
            .desc("Your own message. Asks first; with Shift it doesn't."),
        Row::fixed("Pin or unpin", vec![raw(&["P"])]),
        Row::fixed("Copy the text", vec![raw(&["Mod", "C"])]).desc("When no text is selected."),
        Row::fixed("Select a range of messages", vec![click()])
            .desc("While selecting messages to delete."),
        Row::fixed("Stop selecting messages", esc()),
        Row::fixed(
            "Choose where to forward",
            vec![raw(&["↑"]), raw(&["↓"]), raw(&["Enter"])],
        )
        .desc("In the forward window: move through the list, then send."),
        Row::shortcut(CreatePoll, "Create a poll"),
    ];

    let bots = vec![
        Row::fixed("Open the command list", vec![raw(&["/"])])
            .desc("In a server channel or a DM with a bot."),
        Row::fixed("Move in the list", vec![raw(&["↑"]), raw(&["↓"])]),
        Row::fixed(
            "Choose a command or a suggestion",
            vec![raw(&["Enter"]), raw(&["Tab"])],
        ),
        Row::fixed("Run the chosen command", vec![raw(&["Enter"])]),
        Row::fixed("Close the command list", esc()),
    ];

    let mut navigation = vec![
        Row::shortcut(OpenQuickSwitcher, "Go to a channel, conversation or server")
            .desc("Type a name. Start with # for channels, @ for people or * for servers."),
        Row::shortcut(NavigationChannelUp, "Previous channel"),
        Row::shortcut(NavigationChannelDown, "Next channel"),
        Row::shortcut(NavigationUnreadUp, "Previous unread channel"),
        Row::shortcut(NavigationUnreadDown, "Next unread channel"),
        Row::shortcut(NavigationServerUp, "Previous server"),
        Row::shortcut(NavigationServerDown, "Next server"),
        Row::shortcut(ViewMentions, "Open your mentions"),
        Row::shortcut(OpenEvents, "Open the server's events"),
    ];
    if options.saved_reminders {
        navigation.push(Row::shortcut(ViewSaved, "Open saved messages"));
        navigation.push(Row::shortcut(ViewReminders, "Open reminders"));
    }
    navigation.extend([
        Row::fixed("Plan a new event", vec![raw(&["N"])])
            .desc("On a server's events, if you manage events."),
        Row::fixed(
            "Answer an event: going, maybe, can't go",
            vec![raw(&["G"]), raw(&["M"]), raw(&["X"])],
        )
        .desc("On the event's page."),
        Row::fixed(
            "Open a category's settings",
            vec![raw(&["Mod", "Shift", "E"])],
        )
        .desc("With the category selected in the channel list, if you manage the server."),
        Row::fixed("Search Discover", vec![raw(&["/"])]),
    ]);

    let mut tabs = vec![
        Row::shortcut(TabNew, "New tab").desc("When tabs are on (Settings, Advanced)."),
        Row::shortcut(TabClose, "Close tab"),
        Row::shortcut(TabNext, "Next tab"),
        Row::shortcut(TabPrevious, "Previous tab"),
        Row::shortcut(TabPin, "Pin or unpin the tab"),
        Row::shortcut(TabSplit, "Open or close split view"),
        Row::shortcut(TabSplitFocus, "Move to the other side of split view"),
        Row::shortcut(TabSwap, "Swap the sides of split view"),
        Row::shortcut(TabReopen, "Reopen the last closed tab"),
        Row::shortcut(TabDuplicate, "Duplicate the tab"),
        Row::fixed(
            "Open a link in a new tab",
            vec![vec![KeyCap::Raw("Mod".into()), KeyCap::Msgid("Click")]],
        ),
        Row::fixed("Close a tab", vec![vec![KeyCap::Msgid("Middle click")]]),
    ];
    if options.desktop_app {
        tabs.extend([
            Row::fixed(
                "Desktop app: new tab, close tab, reopen it",
                vec![
                    raw(&["Mod", "T"]),
                    raw(&["Mod", "W"]),
                    raw(&["Mod", "Shift", "T"]),
                ],
            ),
            Row::fixed(
                "Desktop app: next and previous tab",
                vec![raw(&["Ctrl", "Tab"]), raw(&["Ctrl", "Shift", "Tab"])],
            ),
            Row::fixed(
                "Desktop app: a tab by its place",
                vec![raw(&["Mod", "1 … 9"])],
            ),
        ]);
    }

    let portal = vec![
        Row::fixed("Save a command", vec![raw(&["Mod", "Enter"])]),
        Row::fixed("Leave the command editor", esc()).desc("Asks first if you changed something."),
    ];

    let studio = vec![
        Row::fixed("New design", vec![raw(&["N"])]),
        Row::fixed("Search your designs", vec![raw(&["F"])]),
        Row::fixed("Guide marks on or off", vec![raw(&["G"])])
            .desc("In the preview step of a design."),
        Row::fixed("Dark or light background", vec![raw(&["D"])])
            .desc("In the preview step of a design."),
        Row::fixed(
            "Next step, or send the design",
            vec![raw(&["Mod", "Enter"])],
        ),
    ];

    let general = vec![
        Row::shortcut(OpenShortcuts, "Show keyboard shortcuts"),
        Row::shortcut(ToggleStreamer, "Streamer mode on or off"),
        Row::fixed("Close a window or menu", esc()),
    ];

    vec![
        Group {
            title: "Calls",
            rows: calls,
        },
        Group {
            title: "Messages",
            rows: messages,
        },
        Group {
            title: "Bot commands",
            rows: bots,
        },
        Group {
            title: "Navigation",
            rows: navigation,
        },
        Group {
            title: "Tabs",
            rows: tabs,
        },
        Group {
            title: "Developer Portal",
            rows: portal,
        },
        Group {
            title: "Creator Studio",
            rows: studio,
        },
        Group {
            title: "General",
            rows: general,
        },
    ]
}

/// Every msgid this module uses (for a check against the catalog).
pub fn all_msgids() -> Vec<&'static str> {
    let full = ListOptions {
        desktop_app: true,
        saved_reminders: true,
        talk_toggle_key: Some("Backquote".into()),
    };
    let mut out: Vec<&'static str> = ShortcutId::ALL
        .iter()
        .map(|id| shortcut_name(*id))
        .collect();
    out.push(TALK_NOTE);
    for group in groups(&full) {
        out.push(group.title);
        for row in group.rows {
            out.push(row.title);
            out.extend(row.description);
            for caps in row.keys {
                for cap in caps {
                    if let KeyCap::Msgid(id) = cap {
                        out.push(id);
                    }
                }
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_changeable_shortcut_is_listed_once_with_its_name() {
        let full = ListOptions {
            desktop_app: true,
            saved_reminders: true,
            talk_toggle_key: None,
        };
        let ids: Vec<ShortcutId> = groups(&full)
            .into_iter()
            .flat_map(|g| g.rows)
            .filter_map(|r| r.id.map(|id| (id, r.title)))
            .map(|(id, title)| {
                assert_eq!(title, shortcut_name(id));
                id
            })
            .collect();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len());
        assert_eq!(sorted, ShortcutId::ALL);
        // saved and reminders only when they are on
        let few = groups(&ListOptions::default());
        assert!(
            !few.iter()
                .flat_map(|g| &g.rows)
                .any(|r| r.id == Some(ShortcutId::ViewSaved))
        );
    }

    #[test]
    fn talk_row_uses_the_key_label() {
        let opts = ListOptions {
            talk_toggle_key: Some("Backquote".into()),
            ..Default::default()
        };
        let calls = &groups(&opts)[0];
        let row = calls.rows.last().unwrap();
        assert_eq!(row.title, "Talk from other apps (on or off)");
        assert_eq!(row.keys[0][2], KeyCap::Raw("`".into()));
    }

    /// Every msgid is in the app's English catalog (when it is there).
    #[test]
    fn msgids_are_in_the_catalog() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/i18n/en/messages.po"
        );
        let Ok(po) = std::fs::read_to_string(path) else {
            return;
        };
        let po = po.replace("\"\n\"", "");
        for id in all_msgids() {
            let quoted = format!(
                "msgid \"{}\"",
                id.replace('\\', "\\\\").replace('"', "\\\"")
            );
            assert!(po.contains(&quoted), "missing msgid: {id}");
        }
    }
}
