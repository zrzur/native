//! The vendored encryption core is the web's, unchanged (UPSTREAM.md).

use sha2::{Digest, Sha256};

const FILES: &[(&str, &str)] = &[
    (
        "lib.rs",
        "78cddd761d0a5f8f2556605a35075d33b44927a65351934bdafe1f037b4ede74",
    ),
    (
        "bundle.rs",
        "8e351ae09b42f826d92a5ab2c6a2daa48eabf560c8e0cccde344091de746bacb",
    ),
    (
        "wasm.rs",
        "ad470508ce2270aa1c81303e1159ec53162e9661b41b6d602863b5b57b02270a",
    ),
];

fn here(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join(name),
    )
    .unwrap()
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn the_copy_is_the_recorded_one() {
    for (name, want) in FILES {
        assert_eq!(
            hex(&here(name)),
            *want,
            "{name} changed: edit the web's copy and run scripts/sync-e2ee-core.sh"
        );
    }
}

/// When a web checkout is given (`ZRZUR_WEB_DIR`), its core must be the same code
#[test]
fn the_web_checkout_has_the_same_core() {
    let Some(web) = std::env::var_os("ZRZUR_WEB_DIR") else {
        return;
    };
    let dir = std::path::Path::new(&web).join("packages/e2ee-core/src");
    for (name, _) in FILES {
        let theirs = std::fs::read(dir.join(name)).unwrap();
        assert_eq!(
            hex(&theirs),
            hex(&here(name)),
            "{name} differs from the web checkout"
        );
    }
}
