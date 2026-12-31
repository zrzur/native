# Zrzur Calls for Stream Deck

Mute, deafen, camera, share screen, leave the call and show Zrzur, from an Elgato Stream Deck.
Keys and dials (Stream Deck +) both work. The keys follow the app: mute in Zrzur and the key turns red too.

Needs Stream Deck 7.1 or later on Windows 10 or macOS 13, and the Zrzur desktop app.

## Install

1. Open `com.zrzur.calls.streamDeckPlugin` with a double click and confirm in the Stream Deck app.
2. In Zrzur, switch it on in Settings, Keyboard shortcuts, Stream Deck and other controllers.
3. Drag an action from "Zrzur Calls" to a key. Zrzur asks once whether to allow it.

A dimmed key is not connected. Its text says why, and the settings panel of the key says what to do.

## Settings

- **When pressed** (Mute only): mute or unmute, push to talk, only mute, only unmute.
  Push to talk opens the microphone while the key is down. A touch on the touch strip does not, because it has no release.
- **Language**: the same as Stream Deck, or one of seven. Stream Deck has no Arabic and no Russian, so in those two
  only the keys and the settings panel are translated; the list of actions stays in Stream Deck's language.

## Build

The plugin is plain JavaScript without dependencies and runs on the Node.js 24 that Stream Deck brings.
Only the tools need packages: `@elgato/cli` 1.10.8 (MIT) and `@napi-rs/canvas` 1.2.1 (MIT).

```sh
npm ci --ignore-scripts
node build.mjs              # checks, validates and packs into dist/
node build.mjs --icons      # draws the icons again first
node --test "tests/*.test.mjs"
```

`--tools <folder>` uses packages from another folder, `--out <folder>` changes where the file goes.

To work on it without packing, link the folder: `npx streamdeck link com.zrzur.calls.sdPlugin`.

## Privacy

The plugin talks to `127.0.0.1` only. The token from Zrzur is kept in the plugin's global settings, which Stream Deck
stores, and is never logged.

Licence: AGPL-3.0, as the rest of this repository.
