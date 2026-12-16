//! (lane e2ee) End-to-end encrypted calls (proposal 0029), as the web's
//! `rtc/callEncryption.ts` (`CallKeyProvider`) and `rtc/callE2ee.ts`.
//!
//! LiveKit encrypts every audio and video frame with a key every device in
//! the chat's MLS group derives by itself (the MLS exporter "zrzur call v1",
//! `zrzur-e2ee-client`). One shared key per MLS epoch, in slot epoch % 16:
//! a sender moves to the newest slot, a listener keeps the earlier ones, so
//! nobody drops out while a commit reaches everyone. The raw key is handed
//! to LiveKit, which derives the frame key with HKDF-SHA256 (salt
//! "LKFrameEncryptionKey"), as the web's LiveKit does from its HKDF key.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use livekit::Room;
use livekit::e2ee::key_provider::{KeyDerivationAlgorithm, KeyProvider, KeyProviderOptions};
use livekit::e2ee::{E2eeOptions, EncryptionType};

/// LiveKit's key slots: the slot of a key is its MLS epoch modulo this
pub const CALL_KEY_SLOTS: u64 = 16;

/// The slot a call key of this epoch goes in (`callKeySlot`)
pub fn slot(epoch: u64) -> i32 {
    (epoch % CALL_KEY_SLOTS) as i32
}

/// The first key of an encrypted call, from the chat's MLS group
pub struct FirstKey {
    pub key: Vec<u8>,
    pub epoch: u64,
}

/// Where a join gets the first key once the server says the call is encrypted
pub type KeySource =
    Box<dyn FnOnce() -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<FirstKey, String>> + Send>> + Send>;

/// The call's keys (the web's `CallKeyProvider`)
pub struct CallKeys {
    provider: KeyProvider,
    epoch: AtomicI64,
}

impl CallKeys {
    pub fn new(first: FirstKey) -> Arc<Self> {
        let options = KeyProviderOptions {
            // keys come from MLS, never from ratcheting here
            ratchet_window_size: 0,
            ratchet_salt: b"LKFrameEncryptionKey".to_vec(),
            failure_tolerance: -1,
            key_ring_size: CALL_KEY_SLOTS as i32,
            key_derivation_algorithm: KeyDerivationAlgorithm::HKDF,
        };
        let index = slot(first.epoch);
        let provider = KeyProvider::with_shared_key(options, first.key.clone());
        if index != 0 {
            provider.set_shared_key(first.key, index);
        }
        Arc::new(CallKeys { provider, epoch: AtomicI64::new(first.epoch as i64) })
    }

    /// The room's encryption options (`e2ee`, not `encryption`: that one
    /// also encrypts data packets, which the web's LiveKit does not)
    pub fn options(&self) -> E2eeOptions {
        E2eeOptions { encryption_type: EncryptionType::Gcm, key_provider: self.provider.clone() }
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst).max(0) as u64
    }

    /// Use the key of this epoch; an older epoch than the one in use is ignored
    pub fn use_key(&self, room: &Room, key: Vec<u8>, epoch: u64) {
        if epoch as i64 <= self.epoch.load(Ordering::SeqCst) {
            return;
        }
        self.epoch.store(epoch as i64, Ordering::SeqCst);
        self.provider.set_shared_key(key, slot(epoch));
        self.send_with_current(room);
    }

    /// This device's tracks encrypt with the newest key (a new track starts at slot 0)
    pub fn send_with_current(&self, room: &Room) {
        let me = room.local_participant().identity();
        let index = slot(self.epoch());
        for ((who, _), cryptor) in room.e2ee_manager().frame_cryptors() {
            if who == me && cryptor.key_index() != index {
                cryptor.set_key_index(index);
            }
        }
    }
}

/// Whether the join answer says the call is encrypted (`e2eeFlagOf`)
pub fn join_says_encrypted(answer: &zrzur_core::models::CreateVoiceUserResponse) -> bool {
    answer.e2ee == Some(true)
}
