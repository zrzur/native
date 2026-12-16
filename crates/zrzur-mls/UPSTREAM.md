# zrzur-mls: vendored encryption core

`src/lib.rs`, `src/bundle.rs` and `src/wasm.rs` are copies of the web repository's
`packages/e2ee-core/src/` (github.com/zrzur/web), unchanged.

| | |
|---|---|
| Source branch | `release/26.5.2` |
| Source commit | `61d8b42a6b6baaa37eb2b5bbff1ec1ea60adff9d` |
| `lib.rs` SHA-256 | `8b0226c37a7f7855231366ee973d4b25eeab130534c7c2fdb05ebfeb7f4a7430` |
| `bundle.rs` SHA-256 | `8e351ae09b42f826d92a5ab2c6a2daa48eabf560c8e0cccde344091de746bacb` |
| `wasm.rs` SHA-256 | `30e6e58a7ff1cb4d370a44a3cf6929fc13b8d2060fbd5891d7425869b6333fda` |

Never edit these files here. Change the web's copy, then run
`bash scripts/sync-e2ee-core.sh <path to the web checkout>`: it copies the files and
rewrites this table and the hashes in `tests/upstream.rs`.
