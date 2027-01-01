# Building Zrzur (native desktop)

One Rust workspace, one app (`apps/desktop`, GPUI), the same code on Windows,
Linux and macOS. Each system has one command. Nothing here signs, uploads or
publishes anything.

| System | Command | Check only |
|---|---|---|
| Windows | `powershell -ExecutionPolicy Bypass -File scripts\build.ps1` | `scripts\build.ps1 -Check` |
| Linux | `scripts/build.sh` | `scripts/build.sh --check` |
| macOS (on a Mac) | `scripts/build.sh` | `scripts/build.sh --check` |
| macOS without Xcode (Command Line Tools only) | — | `scripts/build.sh --check-mac` |

`-Version 26.6.0` / `--version 26.6.0` sets the product version (else the
crate version). The Rust version comes from `rust-toolchain.toml`; `rustup`
installs it on the first build. Never run a plain `cargo update`: LiveKit is
pinned in `Cargo.lock`.

## Prerequisites

**Windows 10/11 (x64).** Visual Studio Build Tools 2022 (C++ workload, Windows
SDK), rustup, LLVM/clang (for `bindgen`), CMake. The installer is made with
NSIS 3 (portable, see `packaging/build-windows.ps1`).

**Linux (Ubuntu 24.04+ / Debian 13 or the same packages elsewhere).** rustup and

```sh
sudo apt install build-essential clang cmake pkg-config \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev \
  libx11-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev libfreetype-dev \
  libasound2-dev libpulse-dev libssl-dev libdbus-1-dev libzstd-dev \
  libgl-dev libegl-dev libgbm-dev libdrm-dev libglib2.0-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev
```

WebRTC (LiveKit's `libwebrtc.a`) is built against Chromium's own libc++ and
needs **clang 21 or newer** for the C++ glue (`webrtc-sys` stops with "clang++ is
clang 18, but ... requires clang 21"). Ubuntu 24.04 ships 18: install 21 from
LLVM's repository (apt.llvm.org, `llvm-toolchain-noble-21`) and build with
`CC=clang-21 CXX=clang++-21`, as `.github/workflows/native-build.yml` does.

Running needs a Vulkan driver (`mesa-vulkan-drivers` on most computers).
An AppImage is made only when `appimagetool` is on `PATH`.

**macOS 11+ (Apple silicon or Intel).** Xcode (full Xcode, not only the
Command Line Tools: GPUI compiles its Metal shaders with `xcrun metal`),
rustup, CMake (`brew install cmake`).

**No Mac at all?** On Windows, `WORK=<folder> scripts/mac-check/check.sh` (Git Bash)
type-checks the whole app for macOS: stand-ins take the place of Apple's compiler, so it
finds mistakes in the Rust code only. It builds nothing that runs. For that, start the
`native-build` workflow: it packages the app on a Mac, opens it and keeps pictures of its
window (`look-macos-…`).

## Where the outputs land

| System | Files |
|---|---|
| Windows | `<target>\release\zrzur.exe`, `<out>\Zrzur-<version>-native-windows-x64-setup.exe`, `<out>\SHA256SUMS.txt` (defaults in `packaging/build-windows.ps1`) |
| Linux | `<out>/zrzur-<version>-linux-<arch>.tar.gz`, `<out>/zrzur_<version>_<arch>.deb`, `<out>/Zrzur-<version>-<arch>.AppImage` (with appimagetool), `SHA256SUMS.txt` |
| macOS | `<out>/Zrzur.app`, `<out>/Zrzur-<version>-macos-<arch>.dmg`, `SHA256SUMS.txt` |

`<out>` is `$OUT`, default `<target dir>/dist`; the target dir is
`$CARGO_TARGET_DIR`, default `./target`.

## Signing (not done by the scripts)

- **Windows:** sign `zrzur.exe` and the installer (Authenticode, `signtool sign /fd sha256 /tr <timestamp url>`), else SmartScreen warns.
- **macOS:** `scripts/build.sh` signs the app ad hoc (`codesign --sign -`), which is
  not a Developer ID signature; set `MAC_SIGN_IDENTITY="Developer ID Application: …"`
  to sign with a real one (hardened runtime). Full signing needs an Apple Developer ID. `codesign --deep --options runtime --entitlements <file> -s "Developer ID Application: …" Zrzur.app` (entitlements: microphone, camera, network client), then `xcrun notarytool submit … --wait` and `xcrun stapler staple` on the `.dmg`. Until then see *Opening the unsigned Mac app* below.
- **Linux:** none required; a signed apt repository or a detached GPG signature of the files is optional.

### Opening the unsigned Mac app

Zrzur has no Apple Developer ID yet, so the Mac app is signed ad hoc only and
not notarised. macOS refuses to open it the first time. What people do once:

1. Open `Zrzur-<version>-macos-<arch>.dmg` (`arm64` for Apple silicon M1 and
   later, `x86_64` for Intel Macs) and drag **Zrzur** onto **Applications**.
2. Open Zrzur from Applications. macOS says it cannot check it; click **Done**
   (or **Cancel**).
3. **macOS 15 Sequoia and later:** System Settings → Privacy & Security, scroll
   to Security, click **Open Anyway** beside "Zrzur was blocked", confirm with
   the password or Touch ID, then **Open Anyway** again.
   **macOS 11–14:** right-click (Control-click) Zrzur in Applications → **Open**
   → **Open**.

After that it opens normally. Alternative in Terminal (removes the download
mark): `xattr -dr com.apple.quarantine /Applications/Zrzur.app`. If macOS ever
says the app "is damaged", that mark is the cause and the same command fixes it.

Microphone and camera are asked for the first time a call uses them (the texts
are in `packaging/macos/Info.plist`). Screen sharing needs System Settings →
Privacy & Security → Screen & System Audio Recording → Zrzur on; macOS asks the
first time and may need Zrzur restarted. With the ad-hoc signature macOS may ask
again for these after each update (the permission is tied to the exact build).

### Update signing (required for in-app updates)

The app installs an update from inside only when the installer carries
Zrzur's own Ed25519 signature (decision K35; minisign format, prehashed).
The public key is built in: `apps/desktop/keys/update.pub`
(`TRUSTED_KEYS` in `apps/desktop/src/platform/update/sig.rs`). The secret
key never enters a repository.

```sh
# Linux/macOS (Windows: scripts\sign-update.ps1 -File … -Version … -Key … -Feed … -Url …)
scripts/sign-update.sh dist/Zrzur-26.6.0-native-windows-x64-setup.exe 26.6.0 \
  --key <secret key file> \
  --feed latest.json --platform windows-x86_64 \
  --url https://github.com/zrzur/<repo>/releases/download/v26.6.0/Zrzur-26.6.0-native-windows-x64-setup.exe
```

This writes `<installer>.minisig`, sets `version` and the platform's `url`,
`sha256` and `signature` (the `.minisig` file in base64, as the Tauri feed) in
`latest.json`, and checks the result against `update.pub`. The signed
trusted comment is `zrzur-update version=<v> platform=<p> file=<name>`
(`--platform`, default `windows-x86_64`); the app refuses a signature whose
version is not the one the feed announces or whose platform is not its own.
Sign only installers with a platform name, never a portable copy or a tool.
A stable build is never offered a `-beta` version. With the plain
`minisign` tool instead: `minisign -S -s <key> -m <file> -t "zrzur-update version=<v> platform=<p> file=<name>"`.
A feed entry may give `signature_url` (on the same hosts as `url`) instead of
`signature`. An entry without a signature opens the download page instead.

- Tool: `tools/zrzur-sign` (`keygen`, `sign`, `verify`; its own Cargo
  workspace, not part of the app build).
- CI: the key goes in as a repository secret `ZRZUR_UPDATE_KEY` (the key
  file's text) and, for the encrypted key, `ZRZUR_UPDATE_KEY_PASSWORD`; the
  script reads both from the environment. Not set up: the key stays with the
  maintainer, who signs the finished installer on their own computer.
- By hand on Windows: without `-Key`, `sign-update.ps1` opens a window for the
  key file and asks for the password hidden. `-Check` only tells whether the
  key is the one the app trusts.
- The feed: official builds look at `https://zrzur.com/desktop/latest.json`
  (`native-build.yml`); a fork's builds look nowhere.
- Keys: `zrzur-sign keygen --out <dir>` writes the public key and the
  encrypted secret key only; the new password is shown once (store it in
  the password manager or CI secret) unless `--password-out <file>` names a
  file away from the key. `--plain` also writes an unencrypted copy. Files
  are owner-only (0600) on Unix.
- Testing with a local feed: a debug build also trusts the `.pub` file named
  by `ZRZUR_UPDATE_TEST_KEY` (make one with `zrzur-sign keygen --out <dir>
  --name test`) and reads `ZRZUR_UPDATE_FEED` at run time. Release builds
  ignore both.
- Replacing the key: add the new `.pub` to `TRUSTED_KEYS`, release with the
  old key, then sign with the new one; drop the old key a release later.
- Windows Authenticode (above) is a separate, later step: it needs a bought
  code-signing certificate and only stops the SmartScreen warning; the update
  signature is what the app checks.

## Debugging: logs per area, repro files, crash dumps

**Logs.** `env_logger`, default `warn,zrzur=info` (the app binary is `zrzur`, so
its log targets are `zrzur::<module path>`). `RUST_LOG` replaces the default;
keep `warn` first so other areas stay quiet. Filters per area:

| Area | `RUST_LOG` |
|---|---|
| start-up times (`[startup]` lines) | `warn` (on by default) |
| REST calls, 4xx answers (`api: GET /… -> 404`, ids masked) | `warn,zrzur_core::api=debug` |
| events socket (connect, reconnect, ready) | `warn,zrzur_core::gateway=debug,zrzur_core::session=debug` |
| messages, chat view | `warn,zrzur::ui::chat=debug,zrzur::ui::messages=debug` |
| voice and video calls (app side) | `warn,zrzur::voice=debug,zrzur::ui::voice=debug` |
| voice engine, LiveKit, WebRTC | `warn,zrzur_voice=debug,livekit=info,libwebrtc=info` |
| screen share, camera | `warn,zrzur_voice::screen=debug,zrzur_voice::camera=debug` |
| media player (Media Foundation) | `warn,zrzur_media=debug,zrzur::media=debug` |
| end-to-end encryption | `warn,zrzur::e2ee=debug,zrzur_e2ee_client=debug,zrzur_mls=info` |
| local cache, pictures | `warn,zrzur_cache=debug,zrzur::image_cache=debug` |
| game overlay, Rich Presence | `warn,zrzur::overlay=debug` |
| updates | `warn,zrzur::platform::update=debug` |
| notifications | `warn,zrzur::notify=debug` |
| dev commands (`ZRZUR_DEV_COMMANDS`) | `warn,zrzur::devtools=debug` |
| GPUI itself | `warn,gpui=info` |

Logs never carry tokens, message text or ids in the clear; keep it that way in
new `log::` lines (mask ids as `zrzur_core::api` does).

**Repro files.** `tests/repro/` holds dev-command scripts that bring a
development build to the state where a bug shows (`tests/repro/README.md`):
`tests/repro/run.sh <file>` feeds one to the file named by `ZRZUR_DEV_COMMANDS`.
Every bug in `docs/BUGS.md` should name its area, its `RUST_LOG` line and its
repro file.

**Crash dumps.** A Rust panic is written to `crash.log` in the data folder
(`platform/crash.rs`). A native fault (WebRTC/C++, GPU driver, abort) leaves a
minidump in `<data folder>/crashes/` (newest 5 kept) and a line in `crash.log`
(`platform/minidump.rs`, `crash-handler` + `minidumper`; a monitor process
started as `zrzur --crash-monitor …` writes it). Nothing is uploaded; the next
start's notice opens the folder. Open a `.dmp` with WinDbg or Visual Studio
next to the matching `zrzur.pdb` (debug builds keep line tables only:
`[profile.dev] debug = "line-tables-only"`, which is enough for file:line).
`ZRZUR_NO_MINIDUMP=1` turns the monitor off; the dev command `crash-native`
writes a test dump without crashing.

**Screens hold no HTTP.** Code under `apps/desktop/src/ui/` calls named
`zrzur-core` methods (`crates/zrzur-core/src/routes_ui.rs`: `Op` instead of an
HTTP verb, the GIF and Assistant service clients). The test
`ui/no_http.rs` (and `tools/check-ui-http.sh`, the same check without cargo)
fails on `reqwest`, `Method::…`, raw verbs or an HTTP client in a screen.
The UI crates below are held to the same rule (`ui_crates_hold_no_http`):
no HTTP in their code, and no `reqwest`/`hyper`/`zrzur-core` in their
`Cargo.toml`.

**One colour helper each.** `hex` (a `0xRRGGBB` colour) and `mix` /
`mix_straight` (CSS `color-mix`) live in `crates/zrzur-design/src/tokens.rs`
(`crate::theme::tokens::…` in the app). The test `ui/no_copies.rs` (and
`tools/check-ui-copies.sh`) fails on a new `fn hex` / `fn mix` in the app or a
UI crate; the few older ones that mean something else are listed there.

## Crate map (decision K38: the app in crates)

The app crate is being split so an edit rebuilds less and one broken area
does not stop the rest (`native-test/release/split-plan.md`, workspace notes).
Lower crates never call up; the app re-exports what moved, so
`crate::theme::…`, `crate::ui::kit::…`, `crate::ui::dir_text::…`,
`crate::ui::settings::parts::…` paths still work.

| Crate | Holds | Builds on |
|---|---|---|
| `crates/zrzur-types`, `-i18n`, `-bidi`, `-markdown`, `-logic`, `-cache` | data types, languages, bidi layout, Markdown, pure logic, cache | — |
| `crates/zrzur-core` | the API client, gateway, stores (the only HTTP) | the crates above |
| `crates/zrzur-voice`, `-media`, `-mls`, `-e2ee-client` | calls, media engine, end-to-end encryption | core |
| `crates/zrzur-design` | palette, `--z-*` tokens, theme library and saved themes, radius/space/motion scales, `hex`/`mix` (no views) | gpui |
| `crates/zrzur-ui-kit` | the design kit (`components/ui` parts), motion and presence, the tokens in effect (`tok`), right-to-left text (`dir_text`, `bidi_text`, `selection`), emoji table, image cache; `host` = the few answers it needs from the app, set once in `main` | design, i18n, bidi, logic, gpui |
| `crates/zrzur-ui-settings` | the settings area, piece by piece: so far the setting rows and sections (`parts`), the paged table, the unsaved-changes guard, the Appearance preview; the pages still sit in the app (they read `AppState`) | ui-kit, design, i18n, bidi, gpui |
| `apps/desktop` (`zrzur-desktop`) | the app: state, screens, settings, modals, chat, voice, platform; `ui/kit` re-exports the kit and keeps `dialog` and the dev `gallery` | everything above |

`cargo check -p zrzur-ui-kit` checks the kit alone (about 25 s after an edit,
no app build).

## Platform code

Everything that differs per system sits behind one small module with a
`#[cfg(windows)]` / `#[cfg(target_os = "linux")]` / `#[cfg(target_os = "macos")]`
implementation of the same functions (`mod imp`): `apps/desktop/src/platform/`
(single instance, autostart, app identity, links, update, crash log),
`desktop/tray.rs`, `parity/{toast,taskbar,idle}.rs`, `overlay/{win,rpc,activity}.rs`,
`game_mode.rs`, `ui/spellcheck.rs`, `crates/zrzur-media` (Media Foundation),
`crates/zrzur-voice/src/{camera,loopback,keys}.rs`. A system without an
implementation gets a no-op that compiles. What each system has today:
`native-test/inv/xplat.md` (workspace notes) and `.github/workflows/native-build.yml`
(CI file, not enabled).

## End-to-end encryption core (TEMPORARY path)

`crates/zrzur-mls` builds the web client's MLS core (`zrzur-e2ee`, OpenMLS)
from source: its `[lib] path` points at
`../web-2651/packages/e2ee-core/src/lib.rs`, a checkout of the web client next
to this repository. That checkout has to be there for the build. Native and web
share the exact same source, so their encrypted messages and call keys match.
This is temporary until the core gets a home both can depend on (a repository
or crate of its own; Maher decides). The web crate itself is not used as a
dependency because its wasm pins clash with GPUI's.
