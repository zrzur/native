# Web parity map

Maher's rule (2026-12-14): the native app is an exact copy of the web app's design, zero
difference. The **web source code is the reference**: every native view is ported from the web
component file(s) named here (structure, style values, variants and states), not redrawn from a
screenshot. Screenshots and layout dumps only check the result.

Web source: `web-2651/packages/client` (release 26.5.2). Reference data, made from that source and
the running local web (kept outside the repository):

- `styles/*.json`: every `styled()` / `css()` / `cva()` / `sva()` object, parsed from the web source
  with the TypeScript parser (`native-test/extract_styles.cjs`); 742 files, 5,424 objects.
- `tokens.json` (500 live CSS variables), `tokens-static.json` (`--gap-*`, `--borderRadius-*`,
  `--layout-*` from `components/ui/themes/stoatWebTheme.ts`).
- `*.json` page dumps (boxes, colours, fonts of every visible element at 1280x770).

Status: **ported** = rebuilt from the web file; **old** = native view exists but was not ported
from the source yet; **missing** = no native view yet.

## Frame and navigation

| Web file(s) | Native | Status |
|---|---|---|
| `src/interface/Interface.tsx`, `screenLayout/*` | `ui/shell.rs`, `ui/mod.rs` | in work |
| `src/interface/navigation/servers/ServerList.tsx`, `Swoosh.tsx`, `UserMenu.tsx` | `ui/rail.rs` | in work |
| `src/interface/navigation/channels/ServerSidebar.tsx`, `SidebarIcon.tsx`, `common.tsx`, `ServerStats.tsx`, `ViewAsBanner.tsx` | `ui/sidebar.rs` | in work |
| `navigation/channels/HomeSidebar.tsx`, `ConversationSlot.tsx`, `MessageRequests.tsx`, `SpamFolder.tsx` | `ui/sidebar.rs` | in work |
| `navigation/channels/AccountBar.tsx`, `DeviceMenu.tsx` | `ui/sidebar.rs` (user dock) | in work |
| `navigation/MentionsPanel.tsx`, `InboxEntry.tsx`, `SavedPanel.tsx`, `RemindersPanel.tsx` | — | missing |
| `src/interface/home/FirstScreen.tsx`, `HomeCalendar.tsx` | — | missing |
| `src/interface/Friends.tsx` (+ friends components) | `ui/friends.rs` | old |

## Channels and messages

| Web file(s) | Native | Status |
|---|---|---|
| `src/interface/channels/ChannelHeader.tsx`, `ChannelPage.tsx`, `SidePanel.tsx` | `ui/chat.rs` (header) | in work |
| `channels/text/TextChannel.tsx`, `ChannelChat.tsx`, `Composition.tsx`, `ComposerAddPanel.tsx` | `ui/chat.rs` | in work |
| `channels/text/MemberSidebar.tsx` | `ui/members.rs` | in work |
| `channels/text/SearchBox.tsx`, `TextSearchSidebar.tsx` | `ui/chat.rs` (search) | in work |
| `channels/text/ThreadsPanel.tsx`, `ThreadBeside.tsx`, `forum/ForumChannel.tsx` | — | missing |
| `components/ui/components/features/messaging/elements/*` (Container, MessageToolbar, Reactions, Attachment, FileInfo, MessageReply, SystemMessage, ConversationStart, MessageDivider, Embed, Invite…) | `ui/chat.rs` | in work |
| `messaging/composition/MessageBox.tsx`, `FileCarousel.tsx`, `MessageReplyPreview.tsx`, `picker/*` | `ui/chat.rs`, `composer_files.rs`, `emoji_picker.rs` | in work |
| `components/app/interface/channels/text/*` (Message, Messages, EditMessage, history/*, poll/*, interactions/*) | `ui/chat.rs` | in work |
| `components/markdown/*` | `ui/markdown.rs`, `crates/zrzur-markdown` | in work |
| `channels/voice/VoiceChannel.tsx`, `features/voice/**` | `ui/voice_channel.rs`, `voice_panel.rs` | old (works; restyle in work) |

## Menus, dialogs, profile

| Web file(s) | Native | Status |
|---|---|---|
| `components/app/menus/*` (Server, Channel, Category, Message, User, VoiceParticipant context menus) | `ui/modals/*`, `rail.rs`, `sidebar.rs` | old |
| `components/modal/modals/*` (101 dialogs) | `ui/modals/*` (create/join server, invite, channel create/edit/delete, leave, group) | old; most missing |
| `features/profiles/*` (ProfileCard, Banner, Badges, Roles, Mutuals…), `modal/modals/UserProfile.tsx` | `ui/profile.rs` | old |

## Settings

| Web file(s) | Native | Status |
|---|---|---|
| `components/app/interface/settings/` frame (`_layout/*`, `Settings.tsx`) | `ui/settings/mod.rs` | in work |
| `settings/user/*` (account, devices, profile, privacy, connections, appearance, accessibility, language, voice, notifications, keybinds, data, advanced) | `ui/settings/*.rs`, `voice_settings.rs` | in work |
| `settings/server/*` (overview, members, roles, invites, bans, emoji, webhooks…) | `ui/settings/server.rs`, `roles.rs` | in work |

## Sign-in

| Web file(s) | Native | Status |
|---|---|---|
| `components/auth/src/AuthPage.tsx`, `flows/*`, `invite/*` | `ui/login.rs`, `login_art.rs` | in work |

## Not in the desktop app (web-only sites)

`src/interface/admin`, `designs`, `developers`, `events`, `tournaments`, `leagues`, `perks`,
`tickets`, `DesignsSite.tsx`, `DiscoverSite.tsx`: separate sites or later stages (proposal 0042).

## Coverage check

A coverage script (kept outside the repository) assigns every web `.ts/.tsx` file (1,489) to the agent
lane that owns it and lists unowned files (`coverage.json`). On 2026-12-15 all files are owned
except web-only ones (service worker, offline page, PWA, Sentry, Android nag, site host) and
`components/client/e2ee/*` (end-to-end encryption: whole release last). Lanes: frame, chat,
settings, srvset, login, home, menus, dlgmsg, dlgsrv, panels, voice, pages, plus, pkg, logic, kit.
