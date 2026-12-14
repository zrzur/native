//! The seam for encryption at rest.
//!
//! Every value the cache writes (snapshot parts, messages, drafts, outbox
//! entries, settings) passes through [`Cipher::seal`] on the way in and
//! [`Cipher::open`] on the way out. Today the only cipher is [`Plain`].
//!
//! To encrypt later (proposal 0023, "encryption at rest"): implement
//! `Cipher` with an AEAD (XChaCha20-Poly1305 or AES-256-GCM, a random nonce
//! per value stored in front of the ciphertext) under a key made on this
//! device and kept in the OS credential store next to the session token,
//! never in this folder. Give it a new [`Cipher::id`]: a database written
//! with another cipher is dropped and rebuilt on open, so switching needs no
//! migration. What stays readable even then: the row keys (channel ids,
//! message ids, draft channel ids, setting names) and the row counts and
//! sizes. If that metadata must be hidden too, use SQLCipher instead
//! (`rusqlite` feature `bundled-sqlcipher`) and keep `Plain` here.

use crate::Result;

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
