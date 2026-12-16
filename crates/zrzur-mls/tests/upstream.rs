//! The vendored encryption core is the web's, unchanged (UPSTREAM.md).

use sha2::{Digest, Sha256};

const FILES: &[(&str, &str)] = &[
    ("lib.rs", "8b0226c37a7f7855231366ee973d4b25eeab130534c7c2fdb05ebfeb7f4a7430"),
    ("bundle.rs", "8e351ae09b42f826d92a5ab2c6a2daa48eabf560c8e0cccde344091de746bacb"),
    ("wasm.rs", "30e6e58a7ff1cb4d370a44a3cf6929fc13b8d2060fbd5891d7425869b6333fda"),
];

fn here(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(name)).unwrap()
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn the_copy_is_the_recorded_one() {
    for (name, want) in FILES {
        assert_eq!(hex(&here(name)), *want, "{name} changed: edit the web's copy and run scripts/sync-e2ee-core.sh");
    }
}

/// When a web checkout is given (`ZRZUR_WEB_DIR`), its core must be the same code
#[test]
fn the_web_checkout_has_the_same_core() {
    let Some(web) = std::env::var_os("ZRZUR_WEB_DIR") else { return };
    let dir = std::path::Path::new(&web).join("packages/e2ee-core/src");
    for (name, _) in FILES {
        let theirs = std::fs::read(dir.join(name)).unwrap();
        assert_eq!(hex(&theirs), hex(&here(name)), "{name} differs from the web checkout");
    }
}
