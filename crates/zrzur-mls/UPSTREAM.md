# zrzur-mls: vendored encryption core

`src/lib.rs`, `src/bundle.rs` and `src/wasm.rs` are copies of the web repository's
`packages/e2ee-core/src/` (github.com/zrzur/web), unchanged.

| | |
|---|---|
| Source branch | `main` |
| Source commit | `dff82bd06583258d7479a65ddfca14a84cc86e37` |
| `lib.rs` SHA-256 | `78cddd761d0a5f8f2556605a35075d33b44927a65351934bdafe1f037b4ede74` |
| `bundle.rs` SHA-256 | `8e351ae09b42f826d92a5ab2c6a2daa48eabf560c8e0cccde344091de746bacb` |
| `wasm.rs` SHA-256 | `ad470508ce2270aa1c81303e1159ec53162e9661b41b6d602863b5b57b02270a` |

Never edit these files here. Change the web's copy, then run
`bash scripts/sync-e2ee-core.sh <path to the web checkout>`: it copies the files and
rewrites this table and the hashes in `tests/upstream.rs`.
