<p align="center">
  <a href="https://zrzur.com"><img src="https://zrzur.com/brand/favicon.svg" alt="Zrzur" width="96"></a>
</p>

<h1 align="center">Zrzur Desktop</h1>

<p align="center">The Zrzur app for Windows, macOS and Linux, and the Rust core it is built on.</p>

<p align="center">
  <a href="https://github.com/zrzur/native/releases/latest"><img src="https://img.shields.io/github/v/release/zrzur/native?label=release" alt="Latest release"></a>
  <a href="./LICENSE"><img src="https://img.shields.io/github/license/zrzur/native" alt="License: AGPL-3.0"></a>
  <a href="https://github.com/zrzur/native/actions/workflows/native-build.yml"><img src="https://github.com/zrzur/native/actions/workflows/native-build.yml/badge.svg" alt="CI"></a>
</p>

<p align="center">
  <a href="https://zrzur.com">Website</a> ·
  <a href="https://zrzur.com/download">Download</a> ·
  <a href="https://github.com/zrzur/native/releases">Every release</a> ·
  <a href="https://zrzur.cc/zrzur">Official server</a> ·
  <a href="https://github.com/zrzur/zrzur">Zrzur on GitHub</a>
</p>

<p align="center">
  <img src="./docs/pictures/chat.png" alt="A server in Zrzur: channels, a poll in the chat and the member list" width="100%">
</p>

## What is this

This repository is the desktop app of [Zrzur](https://zrzur.com) (زرزور), the open-source group chat for friends and communities, and **Zrzur Core**, the Rust core it is built on. The app draws its own interface on the GPU with [GPUI](https://www.gpui.rs) instead of showing a web page in a window. Windows, Linux and macOS build from the same code.

It took the place of the earlier app in [desktop](https://github.com/zrzur/desktop) with version 27.0.0.

## Features

- Servers, channels, threads, direct messages, roles and server settings
- Voice, video and screen sharing
- Light: about 120 MB of memory at rest, measured with 27.0.1
- Split view, tabs, and layouts for tall screens
- Zrzur Voice: a small window for talking only
- On Windows: keys that work in a game, a game overlay, and a streamer mode that hides Zrzur from recordings
- Seven languages, with Arabic from right to left

<p align="center">
  <img src="./docs/pictures/call.png" alt="A voice call with the chat of the room beside it" width="100%">
</p>

## Download

Get it from [zrzur.com/download](https://zrzur.com/download) or from the [newest release](https://github.com/zrzur/native/releases/latest), which also has the checksums.

| System | File |
|---|---|
| Windows 10 and 11 | `Zrzur-<version>-native-windows-x64-setup.exe` |
| macOS, Apple silicon | `Zrzur-<version>-macos-arm64.dmg` |
| macOS, Intel | `Zrzur-<version>-macos-x86_64.dmg` |
| Linux, Debian and Ubuntu | `zrzur_<version>_amd64.deb` |
| Linux, without installing | `zrzur-<version>-linux-x86_64.tar.gz` |

### Good to know before you start

- The installers are not code-signed yet. On Windows choose **More info**, then **Run anyway**. On macOS open it once from **System Settings**, **Privacy & Security**, **Open Anyway**
- On Windows, versions after 27.1.0 say when a newer one is out: press the download mark in the title bar, then restart. 27.1.0 and older: install the new version over the old one, your sign-in and settings stay. On macOS and Linux the mark opens the download page
- Voice, video and screen sharing were tested on Windows. The computer's sound in a share, game keys and the overlay are for Windows only for now

## What is where

| Folder or file | What it is |
| --- | --- |
| [`apps/`](./apps) | The desktop app, and a template for your own |
| [`crates/`](./crates) | Zrzur Core and the other parts the app is built from |
| [`assets/`](./assets) | The translations |
| [`packaging/`](./packaging) | Installers and icons for Windows, macOS and Linux |
| [`scripts/`](./scripts) | Build, signing and checking scripts |
| [`tools/`](./tools) | Small tools for development and for signing updates |
| [`tests/`](./tests) | Small programs that show a fixed bug again |
| [`integrations/`](./integrations) | Plugins for Stream Deck and StreamController |
| [`docs/`](./docs) | [Steering a call from outside](./docs/CALL-CONTROL.md), how to build, how to build on the core, and what we changed |
| [`vendor/`](./vendor) | Our modified copies of the GPUI crates |
| [`.github/`](./.github) | Checks that run on GitHub, how to contribute, and how to report a security problem |
| [`Cargo.toml`](./Cargo.toml), [`Cargo.lock`](./Cargo.lock), [`rust-toolchain.toml`](./rust-toolchain.toml), [`.cargo/`](./.cargo) | Settings of the Rust tools |
| [`PUBLIC_SOURCE_MANIFEST.json`](./PUBLIC_SOURCE_MANIFEST.json) | The list of reviewed files; `scripts/publication_guard.py` checks it |
| [`CHANGELOG.md`](./CHANGELOG.md) | What changed in every version |
| [`LICENSE`](./LICENSE), [`NOTICE`](./NOTICE) | The licence, and where the code comes from |

### The parts of the app and the core

| Part | What it is |
|---|---|
| `apps/desktop` | the desktop app |
| `apps/template` | a starting point for your own app or bot on Zrzur Core |
| `crates/zrzur-core` | REST client, events socket (resume, reconnect), state store, outbox, saved accounts |
| `crates/zrzur-types` | the server's models and permissions (backend crates, pinned) and the events protocol |
| `crates/zrzur-logic`, `zrzur-markdown`, `zrzur-bidi`, `zrzur-i18n` | app logic, the message markdown dialect, right-to-left layout, translations (`assets/i18n`) |
| `crates/zrzur-voice`, `zrzur-media` | voice, video and screen sharing (LiveKit), media decoding |
| `crates/zrzur-mls`, `zrzur-e2ee-client` | end-to-end encryption (the web client's core, built natively) |
| `crates/zrzur-design`, `zrzur-ui-kit`, `zrzur-ui-settings` | design tokens, the interface kit, settings pages |
| `crates/zrzur-ffi` | bindings for other languages |
| `vendor/` | modified copies of GPUI crates (see `vendor/README.md`) |

## Build

Rust comes from `rust-toolchain.toml` (rustup installs it). Prerequisites per system,
outputs, signing and debugging are in [docs/BUILDING.md](./docs/BUILDING.md).

```sh
scripts/build.sh            # Linux and macOS
scripts\build.ps1           # Windows (PowerShell)
cargo run -p zrzur-desktop  # run a debug build
```

Building your own tool or bot on Zrzur Core: [docs/BUILD-ON-CORE.md](./docs/BUILD-ON-CORE.md).

## Tests

```sh
cargo test --workspace
```

Tests that talk to a server need your own local Zrzur instance
([zrzur/self-hosted](https://github.com/zrzur/self-hosted)):

```sh
ZRZUR_STACK=http://127.0.0.1:54702 cargo test -p zrzur-core --test stack -- --nocapture
```

They sign up fresh accounts through the real sign-up and the mail catcher; no shared
accounts or tokens are written anywhere.

## Releases and changelog

What changed in each version stands in [CHANGELOG.md](./CHANGELOG.md) and, with the files, on the [release pages](https://github.com/zrzur/native/releases). Tags are `v` plus the version, such as `v27.0.3`.

## Contributing and security

- How to contribute (sign-off, the publication guard): [CONTRIBUTING.md](./.github/CONTRIBUTING.md)
- Security problems: do not open an issue, see [SECURITY.md](./.github/SECURITY.md)

## Licence

AGPL-3.0-only, see [LICENSE](./LICENSE). Third-party parts (GPUI crates under Apache-2.0,
Hugeicons, Twemoji flags, IBM Plex and other OFL fonts) and the code ported from the Zrzur
web client and Stoat (formerly Revolt) are listed in [NOTICE](./NOTICE) and
[MODIFICATIONS.md](./docs/MODIFICATIONS.md). Zrzur is not affiliated with Stoat or Revolt.
