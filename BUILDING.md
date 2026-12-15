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

Running needs a Vulkan driver (`mesa-vulkan-drivers` on most computers).
An AppImage is made only when `appimagetool` is on `PATH`.

**macOS 11+ (Apple silicon or Intel).** Xcode (full Xcode, not only the
Command Line Tools: GPUI compiles its Metal shaders with `xcrun metal`),
rustup, CMake (`brew install cmake`).

**No Mac at all?** The app crate cannot be checked for macOS from Linux or Windows:
gpui's Apple build script decides by the *host* system and generates nothing elsewhere,
and the C parts (aws-lc, ring, SQLite, WebRTC, mac-notification-sys) need the macOS
SDK. The crates below the app can be checked from Linux with `zig cc` as the C compiler
(workspace notes: `native-test/lanes/xplat/mac-check2.sh`): zrzur-core, -types, -i18n,
-logic, -cache, -markdown, -bidi and -media (AVFoundation) pass.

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
- **macOS:** needs an Apple Developer ID. `codesign --deep --options runtime --entitlements <file> -s "Developer ID Application: …" Zrzur.app` (entitlements: microphone, camera, network client), then `xcrun notarytool submit … --wait` and `xcrun stapler staple` on the `.dmg`. Unsigned apps open only after right-click → Open.
- **Linux:** none required; a signed apt repository or a detached GPG signature of the files is optional.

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
