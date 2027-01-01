//! The only place that holds keys: the web's encryption Worker
//! (`components/client/e2ee/worker.ts`), operation for operation. The bundle
//! key and the MLS state live here, in memory; callers get locked bytes,
//! ciphertext and the text a person reads. Dropping [`Keys`] wipes them
//! (the core's types zeroize on drop).
//!
//! Byte conventions are the Worker's: a group id is the chat's id as UTF-8,
//! a device's MLS identity is `"<account>:<device id>"`, state and archive
//! are locked for `(account, device)` and `(account, message)`.

use mls::bundle::{self, BundleKey};
use mls::{Device, Incoming};
use zeroize::Zeroizing;

/// Why a key operation failed. Never carries secret material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    /// No bundle key: locked
    Locked,
    /// No device yet
    NoDevice,
    /// The words are not 12 valid recovery words
    BadWords,
    /// Wrong key, wrong account, or changed bytes
    Refused,
    /// MLS refused (tampered, wrong epoch, not a member …)
    Crypto(String),
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeyError::Locked => f.write_str("locked"),
            KeyError::NoDevice => f.write_str("no device"),
            KeyError::BadWords => f.write_str("the recovery words are not valid"),
            KeyError::Refused => f.write_str("refused"),
            KeyError::Crypto(e) => write!(f, "crypto: {e}"),
        }
    }
}

impl From<bundle::BundleError> for KeyError {
    fn from(e: bundle::BundleError) -> Self {
        match e {
            bundle::BundleError::BadWords => KeyError::BadWords,
            bundle::BundleError::Refused | bundle::BundleError::Malformed => KeyError::Refused,
        }
    }
}

impl From<mls::E2eeError> for KeyError {
    fn from(e: mls::E2eeError) -> Self {
        // the core's texts name no key material (a kind and OpenMLS's error name)
        KeyError::Crypto(e.to_string())
    }
}

/// What reading a group message gave
#[derive(Debug)]
pub enum Read {
    /// A chat message: `"<user>:<device>"` of the device that signed it
    Text {
        sender: String,
        text: Zeroizing<String>,
    },
    /// A membership or key change, applied
    Changed,
    /// A change that removed this device: the group is gone here
    Removed,
}

/// A prepared commit (counts only after [`Keys::confirm`])
pub struct Change {
    pub commit: Vec<u8>,
    pub welcome: Option<Vec<u8>>,
    pub group_info: Option<Vec<u8>>,
}

impl From<mls::Change> for Change {
    fn from(c: mls::Change) -> Self {
        Change {
            commit: c.commit,
            welcome: c.welcome,
            group_info: c.group_info,
        }
    }
}

fn b(text: &str) -> &[u8] {
    text.as_bytes()
}

/// The Worker: one account's bundle key and this session's MLS device.
pub struct Keys {
    account: String,
    vault: Option<BundleKey>,
    device: Option<Device>,
    device_id: String,
}

impl Keys {
    /// `start`
    pub fn new(account: &str) -> Self {
        Keys {
            account: account.to_owned(),
            vault: None,
            device: None,
            device_id: String::new(),
        }
    }

    fn vault(&self) -> Result<&BundleKey, KeyError> {
        self.vault.as_ref().ok_or(KeyError::Locked)
    }

    fn device(&self) -> Result<&Device, KeyError> {
        self.device.as_ref().ok_or(KeyError::NoDevice)
    }

    fn device_mut(&mut self) -> Result<&mut Device, KeyError> {
        self.device.as_mut().ok_or(KeyError::NoDevice)
    }

    pub fn unlocked(&self) -> bool {
        self.vault.is_some()
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    /// `create`: a new bundle key and the recovery words (shown once)
    pub fn create(&mut self) -> Result<(Zeroizing<String>, Vec<u8>), KeyError> {
        let vault = BundleKey::generate();
        let words = bundle::new_recovery_words();
        let wrap = bundle::wrap_with_recovery(&vault, &self.account, &words)?;
        self.vault = Some(vault);
        Ok((words, wrap))
    }

    /// `wordsValid`
    pub fn words_valid(words: &str) -> bool {
        bundle::recovery_words_valid(words)
    }

    /// `newRecoveryWrap`
    pub fn new_recovery_wrap(&self) -> Result<(Zeroizing<String>, Vec<u8>), KeyError> {
        let words = bundle::new_recovery_words();
        let wrap = bundle::wrap_with_recovery(self.vault()?, &self.account, &words)?;
        Ok((words, wrap))
    }

    /// `unlockWords`
    pub fn unlock_words(&mut self, words: &str, wrap: &[u8]) -> Result<(), KeyError> {
        self.vault = Some(bundle::unwrap_with_recovery(&self.account, words, wrap)?);
        Ok(())
    }

    /// `unlockPasskey` (also the local wrap that keeps a restart unlocked)
    pub fn unlock_passkey(
        &mut self,
        credential_id: &[u8],
        prf: &[u8],
        wrap: &[u8],
    ) -> Result<(), KeyError> {
        self.vault = Some(bundle::unwrap_with_passkey(
            &self.account,
            credential_id,
            prf,
            wrap,
        )?);
        Ok(())
    }

    /// `wrapPasskey`
    pub fn wrap_passkey(&self, credential_id: &[u8], prf: &[u8]) -> Result<Vec<u8>, KeyError> {
        Ok(bundle::wrap_with_passkey(
            self.vault()?,
            &self.account,
            credential_id,
            prf,
        ))
    }

    /// `openDevice`: the device's state as the server kept it
    pub fn open_device(&mut self, locked: &[u8], device: &str) -> Result<(), KeyError> {
        let state = bundle::unlock_state(self.vault()?, &self.account, device, locked)?;
        self.device = Some(Device::restore(&state)?);
        self.device_id = device.to_owned();
        Ok(())
    }

    /// `newDevice`
    pub fn new_device(&mut self, device: &str) -> Result<(), KeyError> {
        self.vault()?;
        let identity = format!("{}:{}", self.account, device);
        self.device = Some(Device::new(identity.as_bytes())?);
        self.device_id = device.to_owned();
        Ok(())
    }

    /// `lockDevice`: the whole device, locked for the server
    pub fn lock_device(&self) -> Result<Vec<u8>, KeyError> {
        let state = self.device()?.export_state();
        Ok(bundle::lock_state(
            self.vault()?,
            &self.account,
            &self.device_id,
            &state,
        ))
    }

    /// `keyPackages`
    pub fn key_packages(&self, count: usize) -> Result<Vec<Vec<u8>>, KeyError> {
        let device = self.device()?;
        (0..count)
            .map(|_| device.key_package().map_err(KeyError::from))
            .collect()
    }

    /// `lastResortKeyPackage`
    pub fn last_resort_key_package(&self) -> Result<Vec<u8>, KeyError> {
        Ok(self.device()?.last_resort_key_package()?)
    }

    pub fn has_group(&self, group: &str) -> bool {
        self.device.as_ref().is_some_and(|d| d.has_group(b(group)))
    }

    pub fn epoch(&self, group: &str) -> Result<u64, KeyError> {
        Ok(self.device()?.epoch(b(group))?)
    }

    /// The members' identities, `"<user>:<device>"`
    pub fn members(&self, group: &str) -> Result<Vec<String>, KeyError> {
        Ok(self
            .device()?
            .members(b(group))?
            .into_iter()
            .map(|m| String::from_utf8_lossy(&m).into_owned())
            .collect())
    }

    pub fn create_group(&mut self, group: &str) -> Result<(), KeyError> {
        Ok(self.device_mut()?.create_group(b(group))?)
    }

    /// `change`: add devices by KeyPackage, remove members by identity
    pub fn change(
        &mut self,
        group: &str,
        key_packages: &[Vec<u8>],
        remove: &[String],
    ) -> Result<Change, KeyError> {
        let remove: Vec<Vec<u8>> = remove.iter().map(|r| r.as_bytes().to_vec()).collect();
        Ok(self
            .device_mut()?
            .change(b(group), key_packages, &remove)?
            .into())
    }

    /// `refresh`: an empty commit renewing this device's keys
    pub fn refresh(&mut self, group: &str) -> Result<Change, KeyError> {
        Ok(self.device_mut()?.refresh(b(group))?.into())
    }

    /// `callKey`: the chat's call key at its current epoch, and that epoch
    pub fn call_key(&self, group: &str) -> Result<(Zeroizing<Vec<u8>>, u64), KeyError> {
        let device = self.device()?;
        Ok((
            Zeroizing::new(device.call_key(b(group))?),
            device.epoch(b(group))?,
        ))
    }

    pub fn confirm(&mut self, group: &str) -> Result<(), KeyError> {
        Ok(self.device_mut()?.confirm(b(group))?)
    }

    pub fn discard(&mut self, group: &str) -> Result<(), KeyError> {
        Ok(self.device_mut()?.discard(b(group))?)
    }

    pub fn forget(&mut self, group: &str) -> Result<(), KeyError> {
        Ok(self.device_mut()?.forget(b(group))?)
    }

    /// `join`: a Welcome that came for `chat` → the chat's id
    pub fn join(&mut self, chat: &str, welcome: &[u8]) -> Result<String, KeyError> {
        let group = self.device_mut()?.join_as(Some(b(chat)), welcome)?;
        Ok(String::from_utf8_lossy(&group).into_owned())
    }

    /// `joinExternal`: from the GroupInfo asked for `chat` → the chat's id and
    /// the commit
    pub fn join_external(
        &mut self,
        chat: &str,
        group_info: &[u8],
    ) -> Result<(String, Change), KeyError> {
        let (group, change) = self
            .device_mut()?
            .join_external_as(Some(b(chat)), group_info)?;
        Ok((String::from_utf8_lossy(&group).into_owned(), change.into()))
    }

    pub fn encrypt(&mut self, group: &str, text: &str) -> Result<Vec<u8>, KeyError> {
        Ok(self.device_mut()?.encrypt(b(group), b(text))?)
    }

    pub fn read(&mut self, group: &str, message: &[u8]) -> Result<Read, KeyError> {
        Ok(match self.device_mut()?.read(b(group), message)? {
            Incoming::Text { sender, text } => Read::Text {
                sender: String::from_utf8_lossy(&sender).into_owned(),
                text: Zeroizing::new(String::from_utf8_lossy(&text).into_owned()),
            },
            Incoming::Changed => Read::Changed,
            Incoming::Removed => Read::Removed,
        })
    }

    pub fn safety_code(&self, group: &str) -> Result<Vec<u8>, KeyError> {
        Ok(self.device()?.safety_code(b(group))?)
    }

    /// `archiveLock`
    pub fn archive_lock(&self, message: &str, text: &str) -> Result<Vec<u8>, KeyError> {
        Ok(bundle::lock_archive(
            self.vault()?,
            &self.account,
            message,
            b(text),
        ))
    }

    /// `archiveOpen`
    pub fn archive_open(&self, message: &str, data: &[u8]) -> Result<Zeroizing<String>, KeyError> {
        let plain = bundle::unlock_archive(self.vault()?, &self.account, message, data)?;
        Ok(Zeroizing::new(String::from_utf8_lossy(&plain).into_owned()))
    }
}

/// The MLS identity (`"<account>:<device>"`) in a KeyPackage, after its
/// signature and fields are checked as an Add checks them. `None` when the
/// bytes are not a valid KeyPackage or carry no basic credential.
pub fn key_package_identity(bytes: &[u8]) -> Option<String> {
    use openmls::prelude::tls_codec::Deserialize;
    use openmls::prelude::{BasicCredential, KeyPackageIn, OpenMlsProvider, ProtocolVersion};
    let provider = openmls_rust_crypto::OpenMlsRustCrypto::default();
    let package = KeyPackageIn::tls_deserialize_exact(bytes).ok()?;
    let package = package
        .validate(provider.crypto(), ProtocolVersion::Mls10)
        .ok()?;
    let basic = BasicCredential::try_from(package.leaf_node().credential().clone()).ok()?;
    String::from_utf8(basic.identity().to_vec()).ok()
}
