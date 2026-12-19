#!/usr/bin/env sh
# (lane infra) Screens hold no HTTP: the same check as the app's
# `ui/no_http.rs` test, without cargo. Exit 1 and the lines when found.
# (K38 split) Also the UI crates (crates/zrzur-ui-*, crates/zrzur-design):
# their sources, and their Cargo.toml may not name an HTTP crate or zrzur-core.
# Usage: tools/check-ui-http.sh   (from the repository root)
set -eu
cd "$(dirname "$0")/.."
pattern='reqwest|hyper::|ureq::|isahc|http::Method|Method::(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)|"(GET|POST|PUT|PATCH|DELETE)"|Client::builder|Client::new\(|\.http\(\)|http_client\(\)|bearer_auth\('
uidirs="apps/desktop/src/ui"
for d in crates/zrzur-ui-* crates/zrzur-design; do [ -d "$d/src" ] && uidirs="$uidirs $d/src"; done
hits=$(grep -rnE --include='*.rs' "$pattern" $uidirs \
  | grep -v '^apps/desktop/src/ui/no_http.rs:' \
  | grep -vE '^[^:]+:[0-9]+:[[:space:]]*//' \
  | sed -E 's#[[:space:]]//.*$##' | grep -E "$pattern" || true)
for d in crates/zrzur-ui-* crates/zrzur-design; do
  [ -f "$d/Cargo.toml" ] || continue
  deps=$(grep -nE '^[[:space:]]*(reqwest|hyper|ureq|isahc|zrzur-core|zrzur)[[:space:]]*[=.]' "$d/Cargo.toml" | sed "s#^#$d/Cargo.toml:#" || true)
  [ -n "$deps" ] && hits="$hits${hits:+
}$deps"
done
if [ -n "$hits" ]; then
  echo "HTTP details in apps/desktop/src/ui or a UI crate (use a named zrzur-core method, see crates/zrzur-core/src/routes_ui.rs):"
  echo "$hits"
  exit 1
fi
echo "ui/ and the UI crates hold no HTTP: OK"
