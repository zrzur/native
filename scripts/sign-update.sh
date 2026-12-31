#!/usr/bin/env bash
# Signs a desktop installer for the in-app updater (decision K35): writes
# <installer>.minisig and, with --feed, the url/sha256/signature of one
# platform in latest.json. The app refuses an installer without a good
# signature from a key in apps/desktop/keys/. Nothing is uploaded.
#
#   scripts/sign-update.sh <installer> <version> [--key <secret key file>]
#       [--feed latest.json --platform windows-x86_64 --url https://…/<installer>]
#
# The secret key: --key <file>, or ZRZUR_UPDATE_KEY (the key file's text,
# for CI). An encrypted key's password: --password-file <file>, or
# ZRZUR_UPDATE_KEY_PASSWORD. Never commit either. docs/BUILDING.md: "Update signing".
set -euo pipefail
if [ $# -lt 2 ]; then
  sed -n '2,13p' "$0"; exit 2
fi
root="$(cd "$(dirname "$0")/.." && pwd)"
file="$1"; version="$2"; shift 2
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}/zrzur-sign"
cargo run --quiet --release --locked --manifest-path "$root/tools/zrzur-sign/Cargo.toml" -- \
  sign --file "$file" --version "$version" "$@"
cargo run --quiet --release --locked --manifest-path "$root/tools/zrzur-sign/Cargo.toml" -- \
  verify --file "$file" --version "$version" --pub "$root/apps/desktop/keys/update.pub"
