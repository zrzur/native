# Repro files

Dev-command scripts that bring a **development build** to the state where a
bug shows, so anyone (person or AI agent) can see it again in a minute.
Dev commands exist only in debug builds (`apps/desktop/src/devtools.rs`,
`ZRZUR_DEV_COMMANDS`); nothing here works on a release build.

## Run one

1. Start a debug build with a commands file and, for a test account, its own
   data folder:
   `ZRZUR_DEV_COMMANDS=/path/cmd.txt ZRZUR_DATA_DIR=/path/data RUST_LOG=<filter> zrzur`
   (the filter for the area is in `docs/BUILDING.md` › *Debugging*; each file
   names its own on top).
2. Sign in by hand (never put a token or password in a repro file).
3. `tests/repro/run.sh tests/repro/<file>.txt /path/cmd.txt`

## Write one

- One file per bug or per area check: `<area>-<what>.txt`, lower case.
- First lines: `# area:`, `# log:` (the `RUST_LOG` line), `# needs:` (what the
  account must have: a server, a friend, a voice channel …), `# expect:` what
  should be seen.
- Ids of servers and channels differ per account: write them as `<server>`,
  `<channel>` placeholders and say in `# needs:` what they are, or use the
  commands that find things by name (`open-dm <name>`).
- `wait <seconds>` between steps that load something.
- No tokens, passwords, e-mail addresses or real message text.
- Name the file in the bug's entry in `docs/BUGS.md` (workspace).

## Files

| File | Area |
|---|---|
| `startup-home.txt` | start-up, home, friends |
| `chat-send.txt` | a channel's messages, sending |
| `dm-open.txt` | direct messages and groups |
| `settings-tour.txt` | user, server and channel settings pages |
| `language-rtl.txt` | Arabic (right to left) and back |
| `voice-join-leave.txt` | voice channel join, mute, deafen, leave |
| `screen-share.txt` | screen share start/stop, full screen |
| `discover.txt` | Discover and server listing |
| `overlay.txt` | game overlay |
| `crash-native.txt` | native crash dump (monitor check) |
