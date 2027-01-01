//! Linux: Enchant 2, the spell-checking library GNOME, KDE and LibreOffice
//! use (Hunspell, Nuspell, Aspell dictionaries behind it). Loaded at run
//! time, so the app starts on systems without it and checks nothing there.
//!
//! Lane select wrote this on Windows: it is compiled by the Linux build
//! (lane xplat), not yet run on Linux.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};

use libloading::Library;
use zrzur_core::platform_spell::SpellEngine;

type Broker = c_void;
type Dict = c_void;
type DescribeFn =
    extern "C" fn(*const c_char, *const c_char, *const c_char, *const c_char, *mut c_void);

struct Api {
    broker_init: unsafe extern "C" fn() -> *mut Broker,
    broker_free: unsafe extern "C" fn(*mut Broker),
    list_dicts: unsafe extern "C" fn(*mut Broker, DescribeFn, *mut c_void),
    request_dict: unsafe extern "C" fn(*mut Broker, *const c_char) -> *mut Dict,
    free_dict: unsafe extern "C" fn(*mut Broker, *mut Dict),
    check: unsafe extern "C" fn(*mut Dict, *const c_char, isize) -> c_int,
    suggest: unsafe extern "C" fn(*mut Dict, *const c_char, isize, *mut usize) -> *mut *mut c_char,
    free_list: unsafe extern "C" fn(*mut Dict, *mut *mut c_char),
    add: unsafe extern "C" fn(*mut Dict, *const c_char, isize),
}

pub struct Engine {
    api: Api,
    broker: *mut Broker,
    supported: Vec<String>,
    dicts: HashMap<String, *mut Dict>,
    /// keeps the functions in `api` loaded
    _lib: Library,
}

extern "C" fn collect(
    tag: *const c_char,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
    data: *mut c_void,
) {
    if tag.is_null() || data.is_null() {
        return;
    }
    // SAFETY: `data` is the Vec passed to enchant_broker_list_dicts below;
    // `tag` a NUL-terminated string Enchant owns for this call
    let out = unsafe { &mut *(data as *mut Vec<String>) };
    out.push(
        unsafe { CStr::from_ptr(tag) }
            .to_string_lossy()
            .into_owned(),
    );
}

/// A copy of the function `name` (Copy: a function pointer).
unsafe fn sym<T: Copy>(lib: &Library, name: &[u8]) -> Option<T> {
    unsafe { lib.get::<T>(name) }.ok().map(|s| *s)
}

impl Engine {
    pub fn new() -> Option<Engine> {
        // SAFETY: loading Enchant runs no code of ours; the symbols below
        // have the types of enchant.h (Enchant 2)
        unsafe {
            let lib = Library::new("libenchant-2.so.2")
                .or_else(|_| Library::new("libenchant-2.so"))
                .ok()?;
            let api = Api {
                broker_init: sym(&lib, b"enchant_broker_init\0")?,
                broker_free: sym(&lib, b"enchant_broker_free\0")?,
                list_dicts: sym(&lib, b"enchant_broker_list_dicts\0")?,
                request_dict: sym(&lib, b"enchant_broker_request_dict\0")?,
                free_dict: sym(&lib, b"enchant_broker_free_dict\0")?,
                check: sym(&lib, b"enchant_dict_check\0")?,
                suggest: sym(&lib, b"enchant_dict_suggest\0")?,
                free_list: sym(&lib, b"enchant_dict_free_string_list\0")?,
                add: sym(&lib, b"enchant_dict_add\0")?,
            };
            let broker = (api.broker_init)();
            if broker.is_null() {
                return None;
            }
            let mut supported: Vec<String> = Vec::new();
            (api.list_dicts)(
                broker,
                collect,
                &mut supported as *mut Vec<String> as *mut c_void,
            );
            supported.sort();
            supported.dedup();
            Some(Engine {
                api,
                broker,
                supported,
                dicts: HashMap::new(),
                _lib: lib,
            })
        }
    }

    fn dict(&mut self, tag: &str) -> Option<*mut Dict> {
        if !self.dicts.contains_key(tag) {
            let made = CString::new(tag)
                .ok()
                .map(|t| unsafe { (self.api.request_dict)(self.broker, t.as_ptr()) });
            self.dicts
                .insert(tag.to_owned(), made.unwrap_or(std::ptr::null_mut()));
        }
        self.dicts.get(tag).copied().filter(|d| !d.is_null())
    }
}

impl SpellEngine for Engine {
    /// "en_US", "de_DE", "ar" …
    fn languages(&self) -> Vec<String> {
        self.supported.clone()
    }

    fn misspelled(&mut self, tag: &str, word: &str) -> Option<bool> {
        let dict = self.dict(tag)?;
        // SAFETY: a live dictionary; `word` with its byte length
        let found =
            unsafe { (self.api.check)(dict, word.as_ptr() as *const c_char, word.len() as isize) };
        (found >= 0).then_some(found > 0)
    }

    fn suggest(&mut self, tag: &str, word: &str) -> Vec<String> {
        let Some(dict) = self.dict(tag) else {
            return Vec::new();
        };
        let mut n = 0usize;
        // SAFETY: the list holds `n` NUL-terminated strings; freed below
        unsafe {
            let list = (self.api.suggest)(
                dict,
                word.as_ptr() as *const c_char,
                word.len() as isize,
                &mut n,
            );
            if list.is_null() {
                return Vec::new();
            }
            let out = (0..n)
                .map(|i| *list.add(i))
                .filter(|p| !p.is_null())
                .map(|p| CStr::from_ptr(p).to_string_lossy().into_owned())
                .collect();
            (self.api.free_list)(dict, list);
            out
        }
    }

    /// Into the user's personal word list for that language.
    fn learn(&mut self, tag: &str, word: &str) {
        if let Some(dict) = self.dict(tag) {
            unsafe { (self.api.add)(dict, word.as_ptr() as *const c_char, word.len() as isize) };
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: each dictionary once, then the broker; the library is
        // dropped after this
        unsafe {
            for (_, d) in self.dicts.drain() {
                if !d.is_null() {
                    (self.api.free_dict)(self.broker, d);
                }
            }
            (self.api.broker_free)(self.broker);
        }
    }
}
