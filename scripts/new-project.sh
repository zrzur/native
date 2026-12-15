#!/usr/bin/env bash
# Starts a new project on Zrzur Core: copies a template into the workspace,
# renames it and adds it to the workspace members.
#
#   scripts/new-project.sh <name> [--from app|bot|cli] [--dir apps|tools]
#
#   app  (default) apps/template: a GPUI window listing channels and messages
#   bot  crates/zrzur-core/examples/echo_bot.rs as a binary crate
#   cli  crates/zrzur-core/examples/cli_chat.rs as a binary crate
#
# Nothing is committed; check `git diff Cargo.toml` afterwards.
set -euo pipefail

name="${1:-}"; shift || true
from=app; dir=""
while [ $# -gt 0 ]; do
  case "$1" in
    --from) from="$2"; shift 2;;
    --dir) dir="$2"; shift 2;;
    *) echo "unknown option $1" >&2; exit 2;;
  esac
done
if ! [[ "$name" =~ ^[a-z][a-z0-9-]*$ ]]; then
  echo "usage: $0 <name> [--from app|bot|cli] [--dir apps|tools]  (name: lower-case, digits, dashes)" >&2
  exit 2
fi
root="$(cd "$(dirname "$0")/.." && pwd)"
[ -n "$dir" ] || { [ "$from" = app ] && dir=apps || dir=tools; }
target="$root/$dir/$name"
[ -e "$target" ] && { echo "$dir/$name already exists" >&2; exit 1; }
grep -q "\"$dir/$name\"" "$root/Cargo.toml" && { echo "$dir/$name is already a member" >&2; exit 1; }
mkdir -p "$target/src"
# path from the new crate to crates/ (dir is one level deep: ../../crates)
core='../../crates/zrzur-core'

case "$from" in
  app)
    cp "$root/apps/template/src/main.rs" "$target/src/main.rs"
    sed -e "s/^name = \"zrzur-app-template\"/name = \"$name\"/" \
        -e "s/^description = .*/description = \"$name, built on Zrzur Core\"/" \
        -e "s#\.\./\.\./crates/zrzur-core#$core#" \
        "$root/apps/template/Cargo.toml" > "$target/Cargo.toml"
    ;;
  bot|cli)
    example=echo_bot; [ "$from" = cli ] && example=cli_chat
    cp "$root/crates/zrzur-core/examples/$example.rs" "$target/src/main.rs"
    cat > "$target/Cargo.toml" <<TOML
[package]
name = "$name"
description = "$name, built on Zrzur Core"
version.workspace = true
edition.workspace = true
license.workspace = true
publish.workspace = true

[dependencies]
zrzur-core = { path = "$core" }
tokio = { workspace = true }
TOML
    ;;
  *) echo "--from must be app, bot or cli" >&2; rm -rf "$target"; exit 2;;
esac
# rename the binary inside the copied manifest
sed -i -e "s/^name = \"zrzur-app-template\"$/name = \"$name\"/" "$target/Cargo.toml"

# add to the workspace members (before the closing bracket of the list)
python - "$root/Cargo.toml" "$dir/$name" <<'PY'
import sys
path, member = sys.argv[1], sys.argv[2]
s = open(path, encoding="utf-8").read()
start = s.index("members = [")
end = s.index("]", start)
s = s[:end] + f'    "{member}",\n' + s[end:]
open(path, "w", encoding="utf-8").write(s)
PY

cat <<NEXT
Created $dir/$name (from: $from) and added it to the workspace.

Next:
  1. Get a token: a bot's from the developer portal (Settings > Developers), or your own.
     Keep it in the environment, never in a file you commit.
  2. Run it against the local stack:
       ZRZUR_TOKEN=... $( [ "$from" = bot ] && echo "ZRZUR_BOT=1 " )cargo run -p $name
     (ZRZUR_API=https://<your server>/api for another server)
  3. Read docs/BUILD-ON-CORE.md; edit $dir/$name/src/main.rs.
NEXT
