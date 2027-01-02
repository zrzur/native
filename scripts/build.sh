#!/usr/bin/env bash
# One command to build Zrzur for the computer it runs on (Linux or macOS).
# Windows: scripts/build.ps1. Nothing is signed, uploaded or published.
#
#   scripts/build.sh                 release build + packages
#   scripts/build.sh --check         cargo check only (fast, no packages)
#   scripts/build.sh --check-mac     check for aarch64-apple-darwin with shaders compiled at
#                                    run time (a Mac with only the Command Line Tools, no
#                                    Xcode). From Linux it stops at gpui's Apple build script
#                                    and the C crates (no macOS SDK): docs/BUILDING.md
#   scripts/build.sh --version 26.6.0
#
# Linux:  <out>/zrzur-<version>-linux-x86_64.tar.gz, <out>/zrzur_<version>_amd64.deb,
#         and <out>/Zrzur-<version>-x86_64.AppImage when `appimagetool` is on PATH.
# macOS:  <out>/Zrzur.app and <out>/Zrzur-<version>-macos-<arch>.dmg (unsigned).
# <out> is $OUT, default <target dir>/dist. The target dir is $CARGO_TARGET_DIR,
# default ./target. Prerequisites: docs/BUILDING.md.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

mode=build
version="${ZRZUR_VERSION:-}"
while [ $# -gt 0 ]; do
  case "$1" in
    --check) mode=check ;;
    --check-mac) mode=check-mac ;;
    --version) version="$2"; shift ;;
    -h|--help) sed -n '2,18p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done
[ -n "$version" ] && export ZRZUR_VERSION="$version"
target="${CARGO_TARGET_DIR:-$root/target}"
out="${OUT:-$target/dist}"
os="$(uname -s)"

case "$mode" in
  check)
    exec cargo check -p zrzur-desktop ;;
  check-mac)
    # gpui's Metal shaders need xcrun at build time unless compiled at run time
    exec cargo check -p zrzur-desktop --target aarch64-apple-darwin --features mac-runtime-shaders ;;
esac

cargo build --release -p zrzur-desktop
bin="$target/release/zrzur"
[ -x "$bin" ] || { echo "no binary at $bin" >&2; exit 1; }
if [ -z "$version" ]; then
  version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
fi
mkdir -p "$out"

case "$os" in
  Linux)
    arch="$(uname -m)"
    stage="$out/zrzur-$version-linux-$arch"
    rm -rf "$stage"; mkdir -p "$stage"
    install -m755 "$bin" "$stage/zrzur"
    install -m644 packaging/linux/zrzur.desktop "$stage/"
    install -m644 packaging/icons/icon.png "$stage/zrzur.png"
    tar -C "$out" -czf "$stage.tar.gz" "$(basename "$stage")"
    rm -rf "$stage"

    # .deb (dpkg-deb is part of every Debian/Ubuntu)
    if command -v dpkg-deb >/dev/null; then
      deb="$out/deb"; rm -rf "$deb"
      install -Dm755 "$bin" "$deb/usr/bin/zrzur"
      install -Dm644 packaging/linux/zrzur.desktop "$deb/usr/share/applications/cc.zrzur.ZrzurNative.desktop"
      install -Dm644 packaging/icons/icon.png "$deb/usr/share/icons/hicolor/512x512/apps/zrzur.png"
      mkdir -p "$deb/DEBIAN"
      debarch="$(dpkg --print-architecture)"
      sed -e "s/@VERSION@/$version/" -e "s/@ARCH@/$debarch/" packaging/linux/control > "$deb/DEBIAN/control"
      dpkg-deb --root-owner-group --build "$deb" "$out/zrzur_${version}_${debarch}.deb" >/dev/null
      rm -rf "$deb"
    fi

    # AppImage, when appimagetool is installed (it is not downloaded here)
    if command -v appimagetool >/dev/null; then
      app="$out/Zrzur.AppDir"; rm -rf "$app"
      install -Dm755 "$bin" "$app/usr/bin/zrzur"
      install -m644 packaging/linux/zrzur.desktop "$app/zrzur.desktop"
      install -m644 packaging/icons/icon.png "$app/zrzur.png"
      printf '#!/bin/sh\nexec "$(dirname "$(readlink -f "$0")")/usr/bin/zrzur" "$@"\n' > "$app/AppRun"
      chmod 755 "$app/AppRun"
      ARCH="$arch" appimagetool "$app" "$out/Zrzur-$version-$arch.AppImage" >/dev/null
      rm -rf "$app"
    fi
    ;;
  Darwin)
    arch="$(uname -m)"
    app="$out/Zrzur.app"; rm -rf "$app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    install -m755 "$bin" "$app/Contents/MacOS/zrzur"
    sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
    # the icon: icon.png -> AppIcon.icns (sips and iconutil ship with macOS)
    tmp="$(mktemp -d)"
    set_dir="$tmp/AppIcon.iconset"; mkdir -p "$set_dir"
    # sizes up to the source's own (never scaled up)
    src_px="$(sips -g pixelWidth packaging/icons/icon.png | awk '/pixelWidth/ {print $2}')"
    for s in 16 32 128 256 512; do
      sips -z $s $s packaging/icons/icon.png --out "$set_dir/icon_${s}x${s}.png" >/dev/null
      d=$((s * 2))
      if [ "$d" -le "$src_px" ]; then
        sips -z $d $d packaging/icons/icon.png --out "$set_dir/icon_${s}x${s}@2x.png" >/dev/null
      fi
    done
    iconutil -c icns "$set_dir" -o "$app/Contents/Resources/AppIcon.icns"
    plutil -lint "$app/Contents/Info.plist" >/dev/null
    # ad-hoc signature over the whole bundle (no Apple Developer ID yet): an
    # Apple silicon Mac runs no unsigned code, and the bundle's Info.plist
    # (microphone, camera) is sealed with it. People still have to allow the
    # first start once (docs/BUILDING.md, "Opening the unsigned Mac app").
    if [ -z "${MAC_SIGN_IDENTITY:-}" ]; then
      codesign --force --deep --sign - "$app"
    else
      # the hardened runtime gives no microphone or camera without these
      codesign --force --deep --options runtime --entitlements packaging/macos/zrzur.entitlements --sign "$MAC_SIGN_IDENTITY" "$app"
    fi
    codesign --verify --deep --strict "$app"
    # the disk image shows the app beside a link to Applications (drag to install)
    stage="$tmp/dmg"; mkdir -p "$stage"
    cp -R "$app" "$stage/"
    ln -s /Applications "$stage/Applications"
    dmg="$out/Zrzur-$version-macos-$arch.dmg"; rm -f "$dmg"
    # now and then hdiutil finds its own volume busy; a second try works
    for try in 1 2 3 4 5; do
      if hdiutil create -volname Zrzur -srcfolder "$stage" -ov -format UDZO "$dmg"; then break; fi
      [ "$try" -lt 5 ] || { echo "no disk image after $try tries" >&2; exit 1; }
      sleep $((try * 5))
    done
    rm -rf "$tmp"
    [ -n "${MAC_SIGN_IDENTITY:-}" ] || echo "ad-hoc signed only: sign with a Developer ID and notarise (docs/BUILDING.md) when Zrzur has one"
    ;;
  *) echo "unsupported system: $os (Windows: scripts/build.ps1)" >&2; exit 1 ;;
esac

sum() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi; }
( cd "$out" && for f in *.tar.gz *.deb *.AppImage *.dmg; do if [ -f "$f" ]; then sum "$f"; fi; done ) > "$out/SHA256SUMS.txt"
echo "done: $out"
ls -la "$out"
