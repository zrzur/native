#!/usr/bin/env bash
# Downloads LiveKit's prebuilt libwebrtc for this computer (Linux x64, macOS
# arm64/x64) with retries and points webrtc-sys at it (LK_CUSTOM_WEBRTC, in
# $GITHUB_ENV on GitHub Actions, else printed). webrtc-sys downloads the same
# file itself, but with a short timeout and three tries only.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"

# the tag belongs to the webrtc-sys-build in Cargo.lock: update both together
lock_version="$(grep -A1 '^name = "webrtc-sys-build"$' "$root/Cargo.lock" | sed -n 's/^version = "\(.*\)"/\1/p')"
case "$lock_version" in
  0.3.21) tag=webrtc-a545de4 ;;
  *) echo "webrtc-sys-build $lock_version: add its WEBRTC_TAG to scripts/fetch-webrtc.sh" >&2; exit 1 ;;
esac

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) triple=linux-x64-release ;;
  Linux-aarch64) triple=linux-arm64-release ;;
  Darwin-arm64) triple=mac-arm64-release ;;
  Darwin-x86_64) triple=mac-x64-release ;;
  *) echo "no prebuilt WebRTC for $(uname -s)-$(uname -m)" >&2; exit 1 ;;
esac

dest="${WEBRTC_DIR:-${RUNNER_TEMP:-/tmp}/webrtc}"
if [ ! -d "$dest/$triple/lib" ]; then
  mkdir -p "$dest"
  zip="$dest/webrtc-$triple.zip"
  curl -fL --retry 6 --retry-all-errors --retry-delay 10 --connect-timeout 30 \
    -o "$zip" "https://github.com/livekit/rust-sdks/releases/download/$tag/webrtc-$triple.zip"
  rm -rf "$dest/$triple"
  unzip -q "$zip" -d "$dest"
  rm -f "$zip"
fi
[ -d "$dest/$triple/lib" ] || { echo "unexpected archive layout in $dest" >&2; exit 1; }

if [ -n "${GITHUB_ENV:-}" ]; then
  echo "LK_CUSTOM_WEBRTC=$dest/$triple" >> "$GITHUB_ENV"
fi
echo "LK_CUSTOM_WEBRTC=$dest/$triple"
