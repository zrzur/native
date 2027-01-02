# Changelog

Every version of Zrzur Desktop, newest first. The files of each version are on its [release page](https://github.com/zrzur/native/releases).

## [Unreleased]

### Fixed

- Somebody mentioned in a profile opens above that profile; the card stood behind it. A room, a server or a page linked in a profile closes the profile and shows.
- A profile frame whose picture is drawn up to its edge no longer ends in a straight cut: its outer edge and corners fade out softly.
- The effect of a profile starts the moment the profile opens; before, its whole file was fetched and unpacked first.

### New

- **Sets** on the designs page: every whole look a maker published under one name, worn on a card, to put on with one press and to filter by colour. Shown when the server offers it.

## [27.2.0] - 2027-01-02

Zrzur 27.2.0 for the desktop: the last version you have to install by hand on Windows, and profile designs that show everywhere. It works with a server of 27.0 and 27.1 too. To update from an older version, download the installer for your system here and run it; your sign-in and settings stay.

### New

- Ten new fonts for display names, each with a character of its own in Latin and in Arabic letters: bubble, hero, castle, rocker, spooky, orbit, journal, block, royal and jolly; script and pixel are drawn anew. Effects are new too: **Neon** letters glow from within, **Cartoon** ones are lit from above in an outline, **Pop** stands on a solid shadow in a second colour, and **Jelly** has the gloss of a sweet.
- A voice room named in a message, by a mention or by its address, has a card under the text: its server, its name, who is in it right now, and **Join call**. A room that is full, locked or not open to you says so instead.
- **Updates from inside the app, on Windows.** When a newer version is out, a download mark appears in the title bar. Press it, and the app fetches the version, checks that it comes from us, and offers to restart. On macOS and Linux it opens the download page. Version 27.1.0 and older cannot do this yet: install this version over the old one once.

### Changed

- Name styles show from the start, as in the web app: the font, colours and effect somebody chose, or those of their role. They now show in every list: replies, forum posts, threads, pins and search, the people in a voice room and on the tiles of a call, and friends on the home page. Whoever wants plain names switches them off under Advanced.
- Profile designs show from the start: avatar frames, nameplates, profile frames and effects. They were behind one switch that was off until somebody found it. Who had never used the switch, or has it off from before, sees them now; whoever does not want them switches them off under Advanced, and that choice stays.
- Beside a name: a small bell for a message sent without a notification, and a clock for somebody in a timeout (only for those who may give timeouts), as in the web app.
- The list of devices says "Windows": 10 and 11 cannot be told apart there.
- Icons: trying again, turning back, syncing, history, zooming in and out, light and dark, and "opens elsewhere" are drawn anew with whole lines; the old ones broke into dashes at small sizes.
- A voice room in a sentence has the app's own speaker sign in place of an emoji, and mentions have a little room at both ends.

### Fixed

- A bot's card has one shape in every room. In a small one, such as the chat beside a call, the whole card is drawn smaller, picture, words and fields alike, and nothing in it changes place. Five emoji buttons stay on one line.
- Avatar frames also show on the tiles of a call, under a voice room, in a room's lobby, in pins and search, in the inbox and on the home page, on a ringing call, in the small call window, on the tall screen and among the voters of a poll, and a nameplate stands behind its person in the list of conversations.
- A message on its way out has your name and your picture with its frame, like the message that takes its place, and stands right under your last one. Before, its picture changed the moment it was sent.
- Names in several colours: Arabic letters stay joined and none is lost, a name begins with its first colour, the glow also shows in small names and nothing cuts it off, and a nearly black name can be read on the dark theme.
- A nameplate, frame or picture the server was too busy to send is asked for again after a moment; before, it stayed away until the next start.
- Somebody who is offline keeps the full colours of their name in the member list, as on the web.
- The lobby shows people's name styles at once, not only after their chat was opened.
- In the light theme, the note and message fields of a dark profile are drawn in the profile's colours; the note was a white box.
- Your own picture at the top of the settings wears its frame, and your name its style.
- Frames also show on the bar of a running call, among the people at an event, in the lists for a new group and for forwarding, on applications, in the member list of the settings, on a server's lobby page, in teams, in the boxes before a call and for moderation, and among the speakers of a stage.
- A custom emoji in somebody's status is shown as its picture; it was left out.
- **Start a call** in an encrypted chat on a locked device always asks to unlock; while another program was in front, nothing happened.
- The reactions of a call no longer stick out of their box.
- A message with `@everyone`, `@online` or one of your roles is marked as one for you, not only a message with your name.
- Zrzur's own account has the logo as its picture, as on the web.
- Somebody who is offline: the picture no longer shows through the mark at its corner.
- The soundboard and games buttons of the small voice panel are filled like the ones beside them.
- A server named in two scripts shows letters of one: «س», not «سa».
- Round corners are round everywhere: the heading of a box no longer stands out over its corners as a dark square.
- The games button of a call is filled like the buttons beside it.
- Coming events on the tall screen show their names.
- The last word of a message no longer falls to a second line where the first had room for it.
- A custom emoji or a flag inside a hidden spoiler no longer shows before the spoiler is opened.

## [27.1.0] - 2027-01-01

Zrzur 27.1.0 for the desktop: forums, private threads, followed channels, activities, and better screen sharing. It works with a server of 27.0 too; what needs a newer server stays hidden or works as before.

### New

- Activities: a link to one is shown as a card with a picture and **Play** in chats, with the title and the picture its developer gave the link. An activity can also be shared from a private chat, and it is told by which link somebody came and when a friend who plays it comes or goes.
- **Private threads.** A thread can be for the people you add only: switch on "Private thread" when you start it, and add or remove people later from the thread's menu.
- **Forums.** Every post shows who wrote it, its first line, its first picture and the reaction most people chose. Search in the titles, sort by last activity or by date, filter by several tags, load older posts; pinned posts stay on top. A new post takes files: pick, drop or paste them. Inside a post its tags stand at the top and whoever started it is marked "Author". A forum has its own icon, is unread when one of its posts is, and stays marked in the channel list while a post is open; a thread names its channel in the header, and a click leads back. Stages and announcement channels have their icons too. A muted channel no longer shows as unread in the list.
- Right-click a thread or a post to rename it, change its tags, archive, lock or pin it.
- Threads archive themselves after a quiet time, from an hour to a week. The channel's settings hold the choice for new ones.
- **Follow announcement channels.** Right-click one and choose "Follow channel": what is published there arrives in a channel of your own server. Whoever manages messages publishes with "Publish" in the message's menu.
- Screen share: 1440p and 4K where your server allows them, 24 pictures a second for films, and "Internet use" for a slow or a fast upload.
- The volume you set for a person stays after a restart, and somebody you silenced stays silent when they leave a call and come back.
- Voice: "Even out voices" makes quiet and loud people about equally loud, "Voices over streams" turns a shared screen down while someone talks.
- Windows: with a shared window others hear only its app, not your music or messages.
- Windows: games and video you share are compressed by the graphics card, so the game keeps its frame rate. Without one, the share takes only what the processor can carry.
- **Your own server.** A community that runs its own Zrzur server signs in there: the sign-in and sign-up pages name the server in use, and **Change** takes another address (`chat.example.org`). The app looks for a Zrzur server behind it, says what is wrong when there is none it can use, and names the host before anything is sent there. The choice stays for the next sign-in; accounts already signed in keep their own server, and the account lists show where an account is when it is not on zrzur.com.
- On another server the captcha, passkeys, terms, privacy policy and contact are that server's own; what it does not offer is not shown.
- **Calls from a Stream Deck.** Mute, deafen, camera, share, leave and push to talk on the keys of a Stream Deck, with our plugins for Elgato's app (Windows, macOS) and for StreamController (Linux). Switch it on in Settings › Keyboard shortcuts; a new controller asks you first and never learns who you talk to. Programs of your own can use it too: [docs/CALL-CONTROL.md](./docs/CALL-CONTROL.md).
- **Call buttons on the Windows taskbar.** During a call the preview of Zrzur has the microphone, headphones, camera, share and leave under it. Windows 11 shows that a call is on beside its clock, and its own mute works with Zrzur.
- **Touch Bar and menu bar on a Mac.** During a call the same buttons are in the Touch Bar and in a menu at the top of the screen. Not yet tried on a real Mac.

### Changed

- An invitation in a message is a full card: the banner, the icon, the name with the server's tag, who is online and how many members there are, since when, the description, keywords behind **Show details**, and one wide button. Up to five invitations in one message.
- Cards of bots, gifts and events are equally wide.
- Server lobby: the banner stands on its own as a rounded picture, with the icon, the name and the buttons in one row under it; no bar above it.
- A new server's picture is chosen and cropped in the shape servers have, a rounded square.
- A small sprout beside the name of someone who joined the server in the last day, as in the web app.
- The server's menu has **Create channel** and **Create category**, for who may do so.
- New event, new channel and new server: each choice is a box of its own with its sign, and a button that cannot be pressed yet has no glow.
- Polls: choose first, then vote; the results on request, after voting or when the poll is over.
- Right to left: cards in messages, event pages, dialogs, bars and settings start on the right.
- A link to an activity: the card stands in its place, without the bare address above it, and its button says **Start** when nothing is open there and **Join** when people play.
- Embeds and bots' cards: the coloured stripe is equally wide to its ends and cut only by the card's corners, instead of thinning out along them. More room inside, titles and field names a size larger, a grey stripe where an embed has no colour.
- A link to an event is a full card: its picture, when it is, how many are interested, a few lines about it, the server and the place, and **Interested**, which answers right there.
- File sizes are written in the units of your language (Mo, МБ, م.ب).
- English dates in numbers have the day first (14/11/2026), like the long ones and the web app.
- Profiles open at once: the last 60 you looked at are kept in the encrypted store of the account, and a profile is asked for while the pointer rests on somebody, its banner too.
- Your profile in the settings: the name, the pronouns and the text about you are written on the card itself, see-through, at the same place and in the same letters. The name is never an empty field.
- Lobby: the server's banner has its own shape again (3 to 1, up to 320 px high) instead of a strip that showed only its middle.
- The repository's front page is shorter and its README says what is where: `BUILDING.md` and `MODIFICATIONS.md` are in `docs/`, how to contribute and the security policy in `.github/`.
- Plain `http` to a server on a private network is possible once you agreed to it, and the sign-in page says that it is not encrypted. Everywhere else the app still needs `https`.

### Fixed

- The red number of a mention goes away when the message it was in is deleted.

## [27.0.4] - 2026-12-31

Zrzur 27.0.4 for the desktop: a security fix and small corrections, for Windows, macOS and Linux. **Everyone should update.** The server and the web app stay as they are.

### Security

- Drawings (formulas and pictures made of lines) in messages are handled more strictly.

### Fixed

- Icons and emoji in buttons, tags and lists stand exactly in the middle of their line. The emoji of a bot's button hung too low, the microphone jumped when it was muted.
- Appearance > Fonts: the interface and the code font can be chosen from those this computer has. The two lists stood there without doing anything.
- Accessibility > High Contrast works: pure black and white, larger messages, underlined links. Turned off, the theme and size from before come back.
- Advanced > Compact mode works: each message on one line of its own, the time and the name in front of it, no pictures.
- Two choices that never did anything are gone: "Transparency and blur" and "Emoji style".
- The dot before a post's date and before an event's place stands on the right side in Arabic; a button in a bot's card ends where the card does.
- File sizes read the same everywhere, in the unit of the language; a limit of exactly one megabyte is "1 MB".
- What is kept in memory of profiles belongs to one account on one server and goes when the account is left.
- Chinese on Windows: every character of a word has the same font and weight.
- Wrong words in the translations (Spanish "Everyone" and Discover, French Discard, Russian theme modes, Chinese Paid and Full), Arabic texts of the screen share in dialect; words with two meanings have a translation for each place.
- **Full screen** stays over the whole screen instead of shrinking a moment later.
- **A deleted channel** is left at once instead of staying open and empty.
- **Loading placeholders** come to rest instead of moving for ever, which saves power.
- **The events list** follows the account when you switch.

### Known limits

- The installers are not code-signed yet. Windows SmartScreen may warn: choose **More info → Run anyway**. On macOS, open it once from **System Settings → Privacy & Security → Open Anyway**.
- To update from an older version, download the installer for your system here and run it.

### Changed

- The repository's front page is shorter and its README says what is where: `BUILDING.md` and `MODIFICATIONS.md` are in `docs/`, how to contribute and the security policy in `.github/`.

## [27.0.3] - 2026-12-24

Zrzur 27.0.3 for the desktop: fixes for the developer portal, for Windows, macOS and Linux. The server stays on 27.0.2 and the web app on 27.0.0.

### Fixed

- **Bot tokens with two-step sign-in.** Resetting a bot's token failed every time on accounts with two-step sign-in, because the app asked only for the password. It now asks for the code from your authenticator app, or the password on accounts without it. The same goes for deleting a bot and for the HTTP interactions secret and address.
- **Clear reasons.** A wrong code, a refused change or a server problem is named where it happens, instead of "Something went wrong".
- **Try again.** A page of the developer portal that could not load says so and offers another try, instead of looking empty.
- **Bot details.** A new name shows everywhere at once, name, pronouns and description keep to the server's limits, and an OAuth2 redirect that cannot work is named before saving.
- **Arabic.** Sentences with an English word in them no longer lose their order in settings and in the developer portal.

### Known limits

- The installers are not code-signed yet. Windows SmartScreen may warn: choose **More info → Run anyway**. On macOS, open it once from **System Settings → Privacy & Security → Open Anyway**.
- Voice, video and screen sharing were tested on Windows; the computer's sound in a share, game keys and the overlay are Windows-only for now.
- To update from an older version, download the installer for your system here and run it.

New in 27.0.2: Zrzur Voice, a streamer mode that hides the whole app on Windows, and a design pass over every page. See its [release notes](https://github.com/zrzur/native/releases/tag/v27.0.2).

## [27.0.2] - 2026-12-24

Zrzur 27.0.2 for the desktop: Zrzur Voice, a streamer mode that hides the whole app, and a design pass over every page, for Windows, macOS and Linux. The server moves to 27.0.2 with it; the web app stays on 27.0.0.

### New

- **Streamer mode hides Zrzur (Windows).** You keep seeing the app; screen recordings and streams do not: every window, menu, dialog and notification. Turn it on in Settings or with Ctrl+Shift+L.
- **Zrzur Voice.** A small window for talking only: your rooms, the call and its chat, with an arrow at the edge of the screen. Off until you turn it on in Settings › Desktop.
- **Arrange Zrzur by hand.** Put the parts of the window where you want them, add widgets, or use the tall layout.
- **One card for everything you create.** Servers, channels, events, teams and more open as the same short steps.
- **Team crests.** Hundreds of new symbols, places and country names, in the language your team picks.
- **Tabs, video and music.** Tabs have keys and history, videos play inside the app when you ask for it, and music links are a compact card.

### Better

- Every box, list and settings page was gone over: one design, nothing cut in narrow windows or long languages, and many right-to-left (Arabic) fixes.
- At rest the app does nothing: no wake-ups, and memory is handed back while it is out of sight or while you play.
- A lost graphics device is recovered instead of closing the app.
- On macOS: the system's own window buttons, a menu bar, camera, keys and notifications.

### Known limits

- The installers are not code-signed yet. Windows SmartScreen may warn: choose **More info → Run anyway**. On macOS, open it once from **System Settings → Privacy & Security → Open Anyway**.
- Streamer mode was checked on Windows with the system's own ways of recording the screen. It was not tried with every recording program: make a short test recording before you rely on it. It does not hide the app on Linux or on macOS 15 and newer; on older macOS it was not tried.
- Voice, video and screen sharing were tested on Windows; the computer's sound in a share, game keys and the overlay are Windows-only for now.
- To update from an older version, download the installer for your system here and run it.

## [27.0.1] - 2026-12-21

Zrzur 27.0.1 for the desktop: fixes and polish on top of 27.0.0, for Windows, macOS and Linux. The web app and the server stay on 27.0.0.

### What changed

- **Much less memory.** About 120 MB at rest instead of about 1 GB; memory is handed back while the window is out of sight. Pictures, animations, old messages, players and the screen-share picker no longer pile up. Optional features (web players, the crash monitor and others) are off until you turn them on in Settings.
- **Calls.** Under a shared screen, people sit four in a row, with the rest beneath, and one button hides or shows them. Videos you do not see are not received. The speaking ring and the volume slider were fixed.
- **Game overlay.** Redesigned: it stays in the same place in every language, the chat, the call and notices can be placed over the game, and it no longer closes the app.
- **Commands.** Slash commands work as on the web: the list, sub-commands, value suggestions, bot autocomplete, files, buttons, select menus and forms, plus private bot answers in the chat.
- **Looks.** Profile designs, frames and name styles move at the web's speed. Buttons have a finer edge, and many right-to-left (Arabic) fixes went in.
- **Fixed.** The game overlay could close the app in some cases.

### Known limits

- The installers are not code-signed yet. Windows SmartScreen may warn: choose **More info → Run anyway**. On macOS, open it once from **System Settings → Privacy & Security → Open Anyway**.
- Voice, video and screen sharing were tested on Windows; the camera, the computer's sound in a share, game keys and the overlay are Windows-only for now.
- To update from 27.0.0, download the installer for your system here and run it.

## [27.0.0] - 2026-12-19

The new Zrzur desktop app, written in Rust. It is the only Zrzur desktop app from 27.0.0 on, for Windows, macOS and Linux. It replaces the older desktop app (Tauri), which gets no further releases: installing this one over it moves your sign-in and removes the old app.

### What it has

Servers with text and voice channels, direct messages and groups (end-to-end encrypted chats included), voice and video calls, screen sharing, roles and role name styles, teams and server tags, bots and slash commands, stickers, events and the settings of the web app, in seven languages with Arabic right to left. It starts fast and uses a fraction of the memory of a browser-based app.

### Known limits

- The installers are not code-signed yet. Windows SmartScreen may warn: choose **More info → Run anyway**. On macOS, open it once from **System Settings → Privacy & Security → Open Anyway** (or right-click → Open); see `BUILDING.md`.
- Voice, video and screen sharing are built in on every system but were tested on Windows only. The camera, sharing the computer's sound, game keys and the in-game overlay are Windows-only for now.
- The app updates itself on Windows. On macOS and Linux, download the next version from here.
- Encrypted chats are new in this app and covered by automated tests.

## [26.6.0-beta.1] - 2026-12-19



[27.2.0]: https://github.com/zrzur/native/releases/tag/v27.2.0
[27.1.0]: https://github.com/zrzur/native/releases/tag/v27.1.0
[27.0.4]: https://github.com/zrzur/native/releases/tag/v27.0.4
[27.0.3]: https://github.com/zrzur/native/releases/tag/v27.0.3
[27.0.2]: https://github.com/zrzur/native/releases/tag/v27.0.2
[27.0.1]: https://github.com/zrzur/native/releases/tag/v27.0.1
[27.0.0]: https://github.com/zrzur/native/releases/tag/v27.0.0
[26.6.0-beta.1]: https://github.com/zrzur/native/releases/tag/v26.6.0-beta.1
