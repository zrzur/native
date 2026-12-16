#!/usr/bin/env bash
# sync-e2ee-core.sh <web checkout>: copy the web's encryption core into
# crates/zrzur-mls and record its commit and hashes (UPSTREAM.md, tests/upstream.rs).
set -euo pipefail
web=${1:?usage: sync-e2ee-core.sh <path to the web checkout>}
root=$(cd "$(dirname "$0")/.." && pwd)
dst=$root/crates/zrzur-mls
commit=$(git -C "$web" rev-parse HEAD)
branch=$(git -C "$web" rev-parse --abbrev-ref HEAD)
git -C "$web" diff --quiet HEAD -- packages/e2ee-core || { echo "the web's e2ee-core has uncommitted changes" >&2; exit 1; }
for f in lib.rs bundle.rs wasm.rs; do cp "$web/packages/e2ee-core/src/$f" "$dst/src/$f"; done
for f in lib.rs bundle.rs wasm.rs; do
  h=$(sha256sum "$dst/src/$f" | cut -d' ' -f1)
  sed -i -E "s/(\(\"$f\", \")[0-9a-f]{64}/\1$h/" "$dst/tests/upstream.rs"
  sed -i -E "s/(\| \`$f\` SHA-256 \| \`)[0-9a-f]{64}/\1$h/" "$dst/UPSTREAM.md"
done
sed -i -E "s/(\| Source commit \| \`)[0-9a-f]{40}/\1$commit/; s/(\| Source branch \| \`)[^\`]*/\1$branch/" "$dst/UPSTREAM.md"
echo "synced e2ee-core from $branch $commit"
