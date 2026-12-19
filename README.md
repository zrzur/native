# Zrzur native

The native desktop app of [Zrzur](https://zrzur.com) (زرزور), the open-source group chat
for friends and communities, and **Zrzur Core**, the Rust core it is built on. One Rust core
is shared by every app; the desktop interface runs on the GPU with [GPUI](https://www.gpui.rs).
Windows, Linux and macOS build from the same code. Seven languages, right to left included.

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
outputs, signing and debugging are in [BUILDING.md](./BUILDING.md).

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

## Contributing and security

- How to contribute (sign-off, the publication guard): [CONTRIBUTING.md](./CONTRIBUTING.md)
- Security problems: do not open an issue, see [SECURITY.md](./SECURITY.md)

## Licence

AGPL-3.0-only, see [LICENSE](./LICENSE). Third-party parts (GPUI crates under Apache-2.0,
Hugeicons, Twemoji flags, IBM Plex and other OFL fonts) and the code ported from the Zrzur
web client and Stoat (formerly Revolt) are listed in [NOTICE](./NOTICE) and
[MODIFICATIONS.md](./MODIFICATIONS.md). Zrzur is not affiliated with Stoat or Revolt.
