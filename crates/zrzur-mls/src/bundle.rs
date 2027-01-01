//! The locked key bundle (proposal 0023, "Keys never stored in the browser").
//!
//! The server keeps a device's MLS state only locked under a random 256-bit
//! bundle key (BK). BK itself is stored only wrapped: once per passkey (by
//! its WebAuthn PRF output) and once by the recovery words. A browser holds
//! BK and the opened state in memory only.
//!
//! Every lock is AES-256-GCM with a fresh nonce and associated data that
//! names what it is and whose it is, so a blob of one account or one kind is
//! refused as another.

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use hkdf::Hkdf;
use openmls_traits::{random::OpenMlsRand, OpenMlsProvider};
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

const VERSION: u8 = 1;
const NONCE_LEN: usize = 12;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum BundleError {
    #[error("malformed")]
    Malformed,
    #[error("refused: wrong key, wrong account or changed")]
    Refused,
    #[error("the recovery words are not valid")]
    BadWords,
}

/// What a lock protects; part of its associated data
#[derive(Clone, Copy)]
pub enum Kind {
    /// The device's MLS state
    State,
    /// BK wrapped by a passkey (PRF)
    PasskeyWrap,
    /// BK wrapped by the recovery words
    RecoveryWrap,
    /// One message in the account's history archive
    Archive,
}

impl Kind {
    fn label(self) -> &'static [u8] {
        match self {
            Kind::State => b"zrzur bundle state v1",
            Kind::PasskeyWrap => b"zrzur bundle passkey v1",
            Kind::RecoveryWrap => b"zrzur bundle recovery v1",
            Kind::Archive => b"zrzur bundle archive v1",
        }
    }
}

fn random<const N: usize>() -> [u8; N] {
    openmls_rust_crypto::OpenMlsRustCrypto::default()
        .rand()
        .random_array::<N>()
        .expect("system randomness")
}

/// The bundle key: random, lives in memory only
pub struct BundleKey(Zeroizing<[u8; 32]>);

impl BundleKey {
    pub fn generate() -> Self {
        BundleKey(Zeroizing::new(random::<32>()))
    }

    fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

fn associated(kind: Kind, account: &str, extra: &[u8]) -> Vec<u8> {
    let mut out = vec![VERSION];
    for part in [kind.label(), account.as_bytes(), extra] {
        out.extend_from_slice(&(part.len() as u32).to_be_bytes());
        out.extend_from_slice(part);
    }
    out
}

fn lock(key: &[u8; 32], aad: &[u8], plain: &[u8]) -> Vec<u8> {
    let nonce = random::<NONCE_LEN>();
    let sealed = Aes256Gcm::new_from_slice(key)
        .expect("32-byte key")
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad })
        .expect("AES-GCM locking does not fail");
    let mut out = Vec::with_capacity(1 + NONCE_LEN + sealed.len());
    out.push(VERSION);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    out
}

fn unlock(key: &[u8; 32], aad: &[u8], locked: &[u8]) -> Result<Zeroizing<Vec<u8>>, BundleError> {
    if locked.len() < 1 + NONCE_LEN + 16 || locked[0] != VERSION {
        return Err(BundleError::Malformed);
    }
    let (nonce, sealed) = locked[1..].split_at(NONCE_LEN);
    Aes256Gcm::new_from_slice(key)
        .expect("32-byte key")
        .decrypt(Nonce::from_slice(nonce), Payload { msg: sealed, aad })
        .map(Zeroizing::new)
        .map_err(|_| BundleError::Refused)
}

/// The key that wraps BK, from an unlock secret (PRF output or the words'
/// entropy). `salt` is the passkey's credential id, or empty for the words
fn wrapping_key(secret: &[u8], account: &str, kind: Kind, salt: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut info = kind.label().to_vec();
    info.extend_from_slice(account.as_bytes());
    let mut out = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(Some(salt), secret)
        .expand(&info, out.as_mut())
        .expect("32 bytes is a valid HKDF-SHA256 length");
    out
}

/// Lock the device state under BK for the server
pub fn lock_state(bk: &BundleKey, account: &str, device: &str, state: &[u8]) -> Vec<u8> {
    lock(
        bk.bytes(),
        &associated(Kind::State, account, device.as_bytes()),
        state,
    )
}

/// Open the device state the server returned
pub fn unlock_state(
    bk: &BundleKey,
    account: &str,
    device: &str,
    locked: &[u8],
) -> Result<Zeroizing<Vec<u8>>, BundleError> {
    unlock(
        bk.bytes(),
        &associated(Kind::State, account, device.as_bytes()),
        locked,
    )
}

/// The archive key: derived from BK, used for nothing else
fn archive_key(bk: &BundleKey, account: &str) -> Zeroizing<[u8; 32]> {
    wrapping_key(bk.bytes(), account, Kind::Archive, b"")
}

/// Lock one message for the account's history archive. `message` is the
/// message id: an entry moved to another message is refused
pub fn lock_archive(bk: &BundleKey, account: &str, message: &str, plain: &[u8]) -> Vec<u8> {
    lock(
        &archive_key(bk, account),
        &associated(Kind::Archive, account, message.as_bytes()),
        plain,
    )
}

/// Open one message of the history archive
pub fn unlock_archive(
    bk: &BundleKey,
    account: &str,
    message: &str,
    locked: &[u8],
) -> Result<Zeroizing<Vec<u8>>, BundleError> {
    unlock(
        &archive_key(bk, account),
        &associated(Kind::Archive, account, message.as_bytes()),
        locked,
    )
}

/// Wrap BK with a passkey's PRF output (32 bytes from WebAuthn `prf.results.first`)
pub fn wrap_with_passkey(
    bk: &BundleKey,
    account: &str,
    credential_id: &[u8],
    prf: &[u8],
) -> Vec<u8> {
    let key = wrapping_key(prf, account, Kind::PasskeyWrap, credential_id);
    lock(
        &key,
        &associated(Kind::PasskeyWrap, account, credential_id),
        bk.bytes(),
    )
}

/// Open BK with a passkey's PRF output
pub fn unwrap_with_passkey(
    account: &str,
    credential_id: &[u8],
    prf: &[u8],
    wrapped: &[u8],
) -> Result<BundleKey, BundleError> {
    let key = wrapping_key(prf, account, Kind::PasskeyWrap, credential_id);
    to_key(unlock(
        &key,
        &associated(Kind::PasskeyWrap, account, credential_id),
        wrapped,
    )?)
}

fn to_key(bytes: Zeroizing<Vec<u8>>) -> Result<BundleKey, BundleError> {
    let mut key = Zeroizing::new([0u8; 32]);
    if bytes.len() != 32 {
        return Err(BundleError::Malformed);
    }
    key.copy_from_slice(&bytes);
    Ok(BundleKey(key))
}

/// New recovery words: 12 words of the English BIP-39 list (128 random bits
/// and a 4-bit check)
pub fn new_recovery_words() -> Zeroizing<String> {
    let mut entropy = random::<16>();
    let words = bip39::Mnemonic::from_entropy(&entropy).expect("16 bytes is valid BIP-39 entropy");
    entropy.zeroize();
    Zeroizing::new(words.to_string())
}

/// The secret behind recovery words; tolerant of case and extra spaces,
/// refuses a mistyped word (the BIP-39 check)
fn recovery_secret(words: &str) -> Result<Zeroizing<Vec<u8>>, BundleError> {
    let cleaned = Zeroizing::new(
        words
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
    );
    let mnemonic = bip39::Mnemonic::parse_in_normalized(bip39::Language::English, &cleaned)
        .map_err(|_| BundleError::BadWords)?;
    if mnemonic.word_count() != 12 {
        return Err(BundleError::BadWords);
    }
    Ok(Zeroizing::new(mnemonic.to_entropy()))
}

/// Whether recovery words are valid (for the form, before any network)
pub fn recovery_words_valid(words: &str) -> bool {
    recovery_secret(words).is_ok()
}

/// Wrap BK with the recovery words
pub fn wrap_with_recovery(
    bk: &BundleKey,
    account: &str,
    words: &str,
) -> Result<Vec<u8>, BundleError> {
    let key = wrapping_key(&recovery_secret(words)?, account, Kind::RecoveryWrap, b"");
    Ok(lock(
        &key,
        &associated(Kind::RecoveryWrap, account, b""),
        bk.bytes(),
    ))
}

/// Open BK with the recovery words
pub fn unwrap_with_recovery(
    account: &str,
    words: &str,
    wrapped: &[u8],
) -> Result<BundleKey, BundleError> {
    let key = wrapping_key(&recovery_secret(words)?, account, Kind::RecoveryWrap, b"");
    to_key(unlock(
        &key,
        &associated(Kind::RecoveryWrap, account, b""),
        wrapped,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCOUNT: &str = "01ACCOUNTLAYLA";
    const CRED: &[u8] = b"credential-1";

    #[test]
    fn state_locks_and_unlocks_only_for_its_account_and_device() {
        let bk = BundleKey::generate();
        let locked = lock_state(&bk, ACCOUNT, "s1", b"mls state");
        assert_eq!(
            &*unlock_state(&bk, ACCOUNT, "s1", &locked).unwrap(),
            b"mls state"
        );
        assert_eq!(
            unlock_state(&bk, "01OTHER", "s1", &locked).unwrap_err(),
            BundleError::Refused
        );
        assert_eq!(
            unlock_state(&bk, ACCOUNT, "s2", &locked).unwrap_err(),
            BundleError::Refused
        );
        assert_eq!(
            unlock_state(&BundleKey::generate(), ACCOUNT, "s1", &locked).unwrap_err(),
            BundleError::Refused
        );
        let mut changed = locked.clone();
        changed[20] ^= 1;
        assert_eq!(
            unlock_state(&bk, ACCOUNT, "s1", &changed).unwrap_err(),
            BundleError::Refused
        );
    }

    #[test]
    fn a_passkey_opens_its_wrap_and_nothing_else() {
        let bk = BundleKey::generate();
        let prf = [7u8; 32];
        let wrapped = wrap_with_passkey(&bk, ACCOUNT, CRED, &prf);
        let opened = unwrap_with_passkey(ACCOUNT, CRED, &prf, &wrapped).unwrap();
        assert_eq!(opened.bytes(), bk.bytes());
        assert!(unwrap_with_passkey(ACCOUNT, CRED, &[8u8; 32], &wrapped).is_err());
        assert!(unwrap_with_passkey(ACCOUNT, b"credential-2", &prf, &wrapped).is_err());
        assert!(unwrap_with_passkey("01OTHER", CRED, &prf, &wrapped).is_err());
    }

    #[test]
    fn recovery_words_are_twelve_english_words_with_a_check() {
        let words = new_recovery_words();
        assert_eq!(words.split(' ').count(), 12);
        assert!(recovery_words_valid(&words));
        assert_ne!(*words, *new_recovery_words());
        // case and spacing do not matter
        let messy = format!("  {}  ", words.to_uppercase().replace(' ', "   "));
        assert!(recovery_words_valid(&messy));
        // a swapped word fails the check in almost every case; a non-word always fails
        let mut list: Vec<&str> = words.split(' ').collect();
        list[3] = "zrzur";
        assert!(!recovery_words_valid(&list.join(" ")));
        assert!(!recovery_words_valid("abandon abandon abandon"));
    }

    #[test]
    fn recovery_words_open_the_wrap() {
        let bk = BundleKey::generate();
        let words = new_recovery_words();
        let wrapped = wrap_with_recovery(&bk, ACCOUNT, &words).unwrap();
        assert_eq!(
            unwrap_with_recovery(ACCOUNT, &words, &wrapped)
                .unwrap()
                .bytes(),
            bk.bytes()
        );
        let other = new_recovery_words();
        assert!(unwrap_with_recovery(ACCOUNT, &other, &wrapped).is_err());
        assert!(unwrap_with_recovery("01OTHER", &words, &wrapped).is_err());
    }

    #[test]
    fn archive_entries_open_only_for_their_message_and_account() {
        let bk = BundleKey::generate();
        let locked = lock_archive(&bk, ACCOUNT, "01MSG", "مرحبا".as_bytes());
        assert_eq!(
            &*unlock_archive(&bk, ACCOUNT, "01MSG", &locked).unwrap(),
            "مرحبا".as_bytes()
        );
        assert!(unlock_archive(&bk, ACCOUNT, "01OTHER", &locked).is_err());
        assert!(unlock_archive(&bk, "01OTHER", "01MSG", &locked).is_err());
        assert!(unlock_archive(&BundleKey::generate(), ACCOUNT, "01MSG", &locked).is_err());
        // an archive entry is not a device state, nor the other way round
        assert!(unlock_state(&bk, ACCOUNT, "01MSG", &locked).is_err());
        let state = lock_state(&bk, ACCOUNT, "01MSG", b"x");
        assert!(unlock_archive(&bk, ACCOUNT, "01MSG", &state).is_err());
    }

    #[test]
    fn a_passkey_wrap_cannot_be_used_as_a_recovery_wrap() {
        let bk = BundleKey::generate();
        let words = new_recovery_words();
        let secret = recovery_secret(&words).unwrap();
        let wrapped = wrap_with_passkey(&bk, ACCOUNT, b"", &secret);
        assert!(unwrap_with_recovery(ACCOUNT, &words, &wrapped).is_err());
    }
}
