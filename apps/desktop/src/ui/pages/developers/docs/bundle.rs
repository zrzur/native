//! The documentation's text, bundled: `assets/devdocs/docs.bin` holds every
//! Markdown page (en, ar, de), the Bot API inventory parts, the reference
//! translations and the tutorial examples, each deflated on its own
//! (packed by `native-test/tools/pack_devdocs.py` from the web's
//! `src/interface/developers` and `scripts/bot-api/examples`). An entry is
//! inflated the first time a page needs it and kept (`pages.ts` `file`,
//! `inventory.ts` `loadParts`, `examples.ts`, `reference.ts`).

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, LazyLock, Mutex};

use serde_json::Value;

static BLOB: &[u8] = include_bytes!("../../../../../assets/devdocs/docs.bin");

/// name → (offset, length) of the deflated bytes after the index
static INDEX: LazyLock<(usize, HashMap<String, (usize, usize)>)> = LazyLock::new(|| {
    let len = u32::from_le_bytes([BLOB[0], BLOB[1], BLOB[2], BLOB[3]]) as usize;
    let raw: HashMap<String, (usize, usize)> =
        serde_json::from_slice(&BLOB[4..4 + len]).unwrap_or_default();
    (4 + len, raw)
});

static TEXT: LazyLock<Mutex<HashMap<String, Arc<str>>>> = LazyLock::new(Default::default);
static JSON: LazyLock<Mutex<HashMap<String, Arc<Value>>>> = LazyLock::new(Default::default);

/// One entry as text, inflated once.
pub fn text(name: &str) -> Option<Arc<str>> {
    if let Some(t) = TEXT.lock().ok()?.get(name) {
        return Some(t.clone());
    }
    let (base, index) = &*INDEX;
    let (off, len) = *index.get(name)?;
    let mut out = String::new();
    flate2::read::DeflateDecoder::new(&BLOB[base + off..base + off + len])
        .read_to_string(&mut out)
        .ok()?;
    let out: Arc<str> = out.into();
    TEXT.lock().ok()?.insert(name.to_owned(), out.clone());
    Some(out)
}

/// One entry as JSON, parsed once (the text is not kept).
pub fn json(name: &str) -> Option<Arc<Value>> {
    if let Some(v) = JSON.lock().ok()?.get(name) {
        return Some(v.clone());
    }
    let (base, index) = &*INDEX;
    let (off, len) = *index.get(name)?;
    let mut raw = Vec::new();
    flate2::read::DeflateDecoder::new(&BLOB[base + off..base + off + len])
        .read_to_end(&mut raw)
        .ok()?;
    let v: Arc<Value> = Arc::new(serde_json::from_slice(&raw).ok()?);
    JSON.lock().ok()?.insert(name.to_owned(), v.clone());
    Some(v)
}

/// Names of the entries that start with `prefix`.
pub fn names(prefix: &str) -> Vec<String> {
    INDEX
        .1
        .keys()
        .filter(|k| k.starts_with(prefix))
        .cloned()
        .collect()
}
