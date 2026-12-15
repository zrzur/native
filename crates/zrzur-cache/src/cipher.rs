//! Encryption at rest.
//!
//! Every value the cache writes (snapshot parts, messages, drafts, outbox
//! entries, settings) passes through [`Cipher::seal`] on the way in and
//! [`Cipher::open`] on the way out.
//!
//! [`XChaCha`] (proposal 0023, "encryption at rest") seals each value with
//! XChaCha20-Poly1305 under a random 32-byte key made on this device and kept
//! in the OS credential store next to the session token, never in this
//! folder. Each value gets a random 24-byte nonce, stored in front of the
//! ciphertext. [`Plain`] stays for tests and tools. A database written with
//! another [`Cipher::id`] is dropped and rebuilt on open, so switching (or
//! upgrading an old plain cache) needs no migration: it is only a cache.
//!
//! What stays readable even then: the row keys (channel ids, message ids,
//! draft channel ids, setting names) and the row counts and sizes. If that
//! metadata must be hidden too, use SQLCipher instead (`rusqlite` feature
//! `bundled-sqlcipher`).

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

use crate::{Error, Result};

/// Seals values before they are written and opens them after they are read.
pub trait Cipher: Send {
    /// A short, stable name stored in the database. A database written with
    /// another cipher id is wiped on open (it could not be read anyway).
    fn id(&self) -> &'static str;
    /// Plain bytes in, stored bytes out
    fn seal(&self, plain: Vec<u8>) -> Result<Vec<u8>>;
    /// Stored bytes in, plain bytes out. An error makes the value count as
    /// absent, never as a reason to fail the whole read.
    fn open(&self, sealed: Vec<u8>) -> Result<Vec<u8>>;
}

/// No encryption: values are stored as their JSON bytes.
#[derive(Debug, Default, Clone, Copy)]
pub struct Plain;

impl Cipher for Plain {
    fn id(&self) -> &'static str {
        "plain"
    }
    fn seal(&self, plain: Vec<u8>) -> Result<Vec<u8>> {
        Ok(plain)
    }
    fn open(&self, sealed: Vec<u8>) -> Result<Vec<u8>> {
        Ok(sealed)
    }
}

/// Bytes of a cache key.
pub const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;

/// XChaCha20-Poly1305 with a random nonce per value: `nonce || ciphertext+tag`.
pub struct XChaCha {
    aead: XChaCha20Poly1305,
}

impl std::fmt::Debug for XChaCha {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("XChaCha(..)")
    }
}

impl XChaCha {
    /// A cipher under `key` (from [`XChaCha::new_key`], kept by the caller
    /// in the OS credential store).
    pub fn new(key: &[u8; KEY_LEN]) -> Self {
        Self {
            aead: XChaCha20Poly1305::new(key.into()),
        }
    }

    /// A fresh random key from the operating system.
    pub fn new_key() -> Result<Zeroizing<[u8; KEY_LEN]>> {
        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        getrandom::fill(key.as_mut()).map_err(|e| Error::Cipher(format!("random key: {e}")))?;
        Ok(key)
    }
}

impl Cipher for XChaCha {
    fn id(&self) -> &'static str {
        "xchacha20poly1305-v1"
    }
    fn seal(&self, plain: Vec<u8>) -> Result<Vec<u8>> {
        let plain = Zeroizing::new(plain);
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|e| Error::Cipher(format!("random nonce: {e}")))?;
        let sealed = self
            .aead
            .encrypt(XNonce::from_slice(&nonce), plain.as_slice())
            .map_err(|_| Error::Cipher("seal".into()))?;
        let mut out = Vec::with_capacity(NONCE_LEN + sealed.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        Ok(out)
    }
    fn open(&self, sealed: Vec<u8>) -> Result<Vec<u8>> {
        if sealed.len() < NONCE_LEN {
            return Err(Error::Cipher("value too short".into()));
        }
        let (nonce, body) = sealed.split_at(NONCE_LEN);
        self.aead
            .decrypt(XNonce::from_slice(nonce), body)
            .map_err(|_| Error::Cipher("wrong key or damaged value".into()))
    }
}
