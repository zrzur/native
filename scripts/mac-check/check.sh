#!/usr/bin/env bash
# `cargo check` of the whole app for macOS on Windows (Git Bash), without a
# Mac or its SDK: the C, C++ and Metal parts are skipped with a stand-in
# compiler (stub.rs), so this finds mistakes in the Rust code only. Nothing
# is linked and nothing can run. A real build: scripts/build.sh on a Mac, or
# the native-build workflow.
#
#   WORK=E:/zrzur-work/mac-check scripts/mac-check/check.sh [package]
#
# WORK (needs about 6 GB) takes the Mac target of Rust, the stand-ins and
# the build files; your own Rust stays as it is.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; root="$(cd "$here/../.." && pwd)"
work="${WORK:?set WORK to a folder outside the repository}"
pkg="${1:-zrzur-desktop}"
mkdir -p "$work"/{bin,sdk/usr/lib,sdk/usr/include,webrtc/lib,webrtc/include}
work="$(cygpath -m "$work")"
channel="$(sed -n 's/^channel = "\(.*\)"/\1/p' "$root/rust-toolchain.toml")"
if [ ! -x "$work/bin/xcrun.exe" ]; then
  rustc -O "$(cygpath -m "$here/stub.rs")" -o "$work/bin/clang.exe"
  for n in clang++ ar xcrun xcodebuild; do cp "$work/bin/clang.exe" "$work/bin/$n.exe"; done
fi
for n in webrtc desktop_capture; do echo "defines = -DNDEBUG" > "$work/webrtc/$n.ninja"; done
export RUSTUP_HOME="$work/rustup" CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$work/target}" CARGO_INCREMENTAL=0
export SDKROOT="$work/sdk" MACOSX_DEPLOYMENT_TARGET=11.0 LK_CUSTOM_WEBRTC="$work/webrtc"
export CC_aarch64_apple_darwin="$work/bin/clang.exe" CXX_aarch64_apple_darwin="$work/bin/clang++.exe" AR_aarch64_apple_darwin="$work/bin/ar.exe"
PATH="$(cygpath -u "$work/bin"):$PATH"
rustup toolchain install "$channel" --profile minimal -t aarch64-apple-darwin --no-self-update
cd "$root"
features=(); [ "$pkg" = zrzur-desktop ] && features=(--features mac-runtime-shaders)
check() { cargo check --keep-going -p "$pkg" --target aarch64-apple-darwin "${features[@]}"; }
log="$work/check.log"
if check > "$log" 2>&1; then code=0; else code=$?; fi
# gpui's Apple build script writes its shaders on a Mac only
if grep -q "stitched_shaders.metal" "$log"; then
  for d in "$CARGO_TARGET_DIR"/aarch64-apple-darwin/debug/build/gpui_platform_apple/*/out; do echo > "$d/stitched_shaders.metal"; done
  if check > "$log" 2>&1; then code=0; else code=$?; fi
fi
grep -E "^error" -A12 "$log" || true
echo "macOS check: exit $code (all of it: $log)"
exit "$code"
