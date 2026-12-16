#!/usr/bin/env sh
# (lane infra) Screens hold no HTTP: the same check as the app's
# `ui/no_http.rs` test, without cargo. Exit 1 and the lines when found.
# Usage: tools/check-ui-http.sh   (from the repository root)
set -eu
cd "$(dirname "$0")/.."
pattern='reqwest|hyper::|ureq::|isahc|http::Method|Method::(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)|"(GET|POST|PUT|PATCH|DELETE)"|Client::builder|Client::new\(|\.http\(\)|http_client\(\)|bearer_auth\('
hits=$(grep -rnE --include='*.rs' "$pattern" apps/desktop/src/ui \
  | grep -v '^apps/desktop/src/ui/no_http.rs:' \
  | grep -vE '^[^:]+:[0-9]+:[[:space:]]*//' \
  | sed -E 's#[[:space:]]//.*$##' | grep -E "$pattern" || true)
if [ -n "$hits" ]; then
  echo "HTTP details in apps/desktop/src/ui (use a named zrzur-core method, see crates/zrzur-core/src/routes_ui.rs):"
  echo "$hits"
  exit 1
fi
echo "ui/ holds no HTTP: OK"
