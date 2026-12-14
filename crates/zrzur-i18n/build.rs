//! Turns `assets/i18n/<code>/messages.po` into compact tables in `OUT_DIR`.
//!
//! The `.po` files are about 2 MB each, mostly source references. Each table
//! keeps only what the runtime needs: `key \0 message \0` records, where the
//! key is the `msgid`, prefixed with `msgctxt` and `\u{4}` when there is a
//! context (the gettext convention). Fuzzy, obsolete and untranslated entries
//! are left out, and so are English entries whose text equals their key (the
//! key fallback returns the same text).

#[allow(dead_code)]
#[path = "src/po.rs"]
mod po;

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::PathBuf;

/// Catalogue codes, in the order of `Locale`
const CODES: [&str; 7] = ["en", "ar", "de", "fr", "es", "ru", "zh-Hans"];

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let assets = manifest.join("../../assets/i18n");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    println!("cargo:rerun-if-changed=src/po.rs");

    for code in CODES {
        let path = assets.join(code).join("messages.po");
        println!("cargo:rerun-if-changed={}", path.display());
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let entries = po::parse(&source).unwrap_or_else(|e| panic!("{}: {e}", path.display()));

        let mut table = String::with_capacity(source.len() / 3);
        let mut seen = HashSet::new();
        let mut plural_entries = 0usize;
        for entry in &entries {
            if entry.is_header() || entry.is_fuzzy() {
                continue;
            }
            if entry.msgid_plural.is_some() {
                // Lingui writes plurals as ICU inside msgid; gettext plurals
                // would need the Plural-Forms formula, which we do not use
                plural_entries += 1;
                continue;
            }
            let Some(message) = entry.translation() else {
                continue;
            };
            let key = match &entry.msgctxt {
                Some(ctx) => format!("{ctx}\u{4}{}", entry.msgid),
                None => entry.msgid.clone(),
            };
            if code == "en" && message == entry.msgid {
                continue;
            }
            assert!(
                !key.contains('\0') && !message.contains('\0'),
                "{}: NUL inside `{key}`",
                path.display()
            );
            if !seen.insert(key.clone()) {
                println!("cargo:warning={code}: duplicate key {key:?}, keeping the first one");
                continue;
            }
            table.push_str(&key);
            table.push('\0');
            table.push_str(message);
            table.push('\0');
        }
        if plural_entries > 0 {
            println!("cargo:warning={code}: {plural_entries} gettext msgid_plural entries skipped");
        }
        fs::write(out_dir.join(format!("{code}.table")), table).expect("write table");
    }
}
