#!/usr/bin/env sh
# (K38 split) No new colour helper copies: `fn hex` / `fn mix` live in
# zrzur-design (crates/zrzur-design/src/tokens.rs). The same check as the
# app's `ui/no_copies.rs` test (its KNOWN list), without cargo.
# Usage: tools/check-ui-copies.sh   (from the repository root)
set -eu
cd "$(dirname "$0")/.."
known='apps/desktop/src/platform/update.rs:1
apps/desktop/src/platform/update/sig.rs:1
apps/desktop/src/ui/pages/designs/data.rs:1
apps/desktop/src/ui/pages/designs/dock.rs:1
apps/desktop/src/ui/profile/avatar_tone.rs:2
apps/desktop/src/ui/profile/tone.rs:1
apps/desktop/src/ui/settings/server/server_tag.rs:1
apps/desktop/src/ui/tabs/glide.rs:1
crates/zrzur-design/src/tokens.rs:2
crates/zrzur-design/src/saved.rs:1'
dirs="apps/desktop/src"
for d in crates/zrzur-ui-* crates/zrzur-design; do [ -d "$d/src" ] && dirs="$dirs $d/src"; done
bad=""
for f in $(grep -rlE --include='*.rs' 'fn (hex|mix)[(<]' $dirs | sed 's#\\#/#g' | sort); do
  case "$f" in */ui/no_copies.rs) continue;; esac
  n=$(grep -E 'fn (hex|mix)[(<]' "$f" | grep -cvE '^[[:space:]]*//' || true)
  allowed=$(printf '%s\n' "$known" | grep "^$f:" | cut -d: -f2)
  [ -z "$allowed" ] && allowed=0
  [ "$n" -gt "$allowed" ] && bad="$bad$f: $n fn hex/mix (allowed $allowed)
"
done
if [ -n "$bad" ]; then
  echo "A new colour helper copy: use crate::theme::tokens::{hex, mix, mix_straight} (zrzur-design):"
  printf '%s' "$bad"
  exit 1
fi
echo "no new fn hex / fn mix copies: OK"
