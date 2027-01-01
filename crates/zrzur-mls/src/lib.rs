//! Zrzur end-to-end encryption core (proposal 0023).
//!
//! MLS (RFC 9420) through OpenMLS, with the mandatory ciphersuite
//! `MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519`. One [`Device`] is one MLS
//! member (one signed-in session). Everything that leaves a device is a
//! TLS-serialised MLS message (bytes); the server only relays them.
//!
//! This crate is shared: compiled to WebAssembly for the web client (in a
//! Worker) and used natively by the desktop app (Tauri) later.

use openmls::messages::group_info::GroupInfo;
use openmls::prelude::{tls_codec::*, *};
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::OpenMlsRustCrypto;

/// The one ciphersuite Zrzur uses
pub const CIPHERSUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;

/// Exporter label of the key for a call in a chat (LiveKit E2EE)
pub const CALL_KEY_LABEL: &str = "zrzur call v1";

const STATE_VERSION: u8 = 1;

/// Plaintext is padded to a multiple of this many bytes
const PADDING: usize = 64;

/// How many epochs back a late message can still be opened
const PAST_EPOCHS: usize = 5;

#[derive(Debug, thiserror::Error)]
pub enum E2eeError {
    #[error("crypto: {0}")]
    Crypto(String),
    #[error("malformed message")]
    Malformed,
    #[error("no such group")]
    NoGroup,
    #[error("saved state is not valid")]
    BadState,
    #[error("an invitation to another group, or to one this device is already in")]
    OtherGroup,
}

pub mod bundle;

fn crypto<E: std::fmt::Debug>(error: E) -> E2eeError {
    E2eeError::Crypto(format!("{error:?}"))
}

/// One member: a signed-in session of an account
pub struct Device {
    identity: Vec<u8>,
    provider: OpenMlsRustCrypto,
    signer: SignatureKeyPair,
    credential: CredentialWithKey,
    groups: std::collections::HashMap<Vec<u8>, MlsGroup>,
    /// Groups joined from outside whose commit the server has not accepted yet
    unconfirmed: std::collections::HashSet<Vec<u8>>,
}

/// What happened when a device read an incoming message
#[derive(Debug, PartialEq, Eq)]
pub enum Incoming {
    /// A chat message, decrypted, with the identity of the device that sent it
    Text { sender: Vec<u8>, text: Vec<u8> },
    /// A membership or key change, applied
    Changed,
    /// A change that removed this device: the group is gone from it
    Removed,
}

impl Device {
    /// A new device for `identity` (for example "<user id>:<session id>")
    pub fn new(identity: &[u8]) -> Result<Self, E2eeError> {
        let provider = OpenMlsRustCrypto::default();
        let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm()).map_err(crypto)?;
        signer.store(provider.storage()).map_err(crypto)?;
        let credential = CredentialWithKey {
            credential: BasicCredential::new(identity.to_vec()).into(),
            signature_key: signer.public().into(),
        };
        Ok(Device {
            identity: identity.to_vec(),
            provider,
            signer,
            credential,
            groups: Default::default(),
            unconfirmed: Default::default(),
        })
    }

    /// The whole device as bytes, to be locked with the bundle key
    /// ([`bundle::lock_state`]) and kept by the server. Never store it plain
    pub fn export_state(&self) -> zeroize::Zeroizing<Vec<u8>> {
        let mut out = zeroize::Zeroizing::new(vec![STATE_VERSION]);
        let put = |out: &mut Vec<u8>, bytes: &[u8]| {
            out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
            out.extend_from_slice(bytes);
        };
        put(&mut out, &self.identity);
        put(&mut out, self.signer.public());
        let mut ids: Vec<&Vec<u8>> = self.groups.keys().collect();
        ids.sort();
        out.extend_from_slice(&(ids.len() as u32).to_be_bytes());
        for id in ids {
            put(&mut out, id);
        }
        let values = self.provider.storage().values.read().expect("storage lock");
        let mut entries: Vec<(&Vec<u8>, &Vec<u8>)> = values.iter().collect();
        entries.sort();
        out.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for (key, value) in entries {
            put(&mut out, key);
            put(&mut out, value);
        }
        out
    }

    /// A device again from [`Device::export_state`]
    pub fn restore(state: &[u8]) -> Result<Self, E2eeError> {
        let mut rest = state;
        let mut take = |len: usize| -> Result<&[u8], E2eeError> {
            if rest.len() < len {
                return Err(E2eeError::BadState);
            }
            let (head, tail) = rest.split_at(len);
            rest = tail;
            Ok(head)
        };
        if take(1)? != [STATE_VERSION] {
            return Err(E2eeError::BadState);
        }
        fn len(bytes: &[u8]) -> usize {
            u32::from_be_bytes(bytes.try_into().expect("4 bytes")) as usize
        }
        let identity = {
            let n = len(take(4)?);
            take(n)?.to_vec()
        };
        let public = {
            let n = len(take(4)?);
            take(n)?.to_vec()
        };
        let group_count = len(take(4)?);
        let mut ids = Vec::new();
        for _ in 0..group_count {
            let n = len(take(4)?);
            ids.push(take(n)?.to_vec());
        }
        let provider = OpenMlsRustCrypto::default();
        {
            let mut values = provider.storage().values.write().expect("storage lock");
            let count = len(take(4)?);
            for _ in 0..count {
                let n = len(take(4)?);
                let key = take(n)?.to_vec();
                let n = len(take(4)?);
                let value = take(n)?.to_vec();
                values.insert(key, value);
            }
        }
        if !rest.is_empty() {
            return Err(E2eeError::BadState);
        }
        let signer = SignatureKeyPair::read(
            provider.storage(),
            &public,
            CIPHERSUITE.signature_algorithm(),
        )
        .ok_or(E2eeError::BadState)?;
        let credential = CredentialWithKey {
            credential: BasicCredential::new(identity.clone()).into(),
            signature_key: signer.public().into(),
        };
        let mut groups = std::collections::HashMap::new();
        for id in ids {
            let group = MlsGroup::load(provider.storage(), &GroupId::from_slice(&id))
                .map_err(crypto)?
                .ok_or(E2eeError::BadState)?;
            groups.insert(id, group);
        }
        Ok(Device {
            identity,
            provider,
            signer,
            credential,
            groups,
            unconfirmed: Default::default(),
        })
    }

    /// A fresh KeyPackage others use to add this device (serialised)
    pub fn key_package(&self) -> Result<Vec<u8>, E2eeError> {
        let bundle = KeyPackage::builder()
            .build(
                CIPHERSUITE,
                &self.provider,
                &self.signer,
                self.credential.clone(),
            )
            .map_err(crypto)?;
        bundle
            .key_package()
            .tls_serialize_detached()
            .map_err(crypto)
    }

    /// A last-resort KeyPackage (serialised): the server hands it out only
    /// when this device has no other left, and its private key is kept
    /// after a Welcome, so it can let the device in more than once
    pub fn last_resort_key_package(&self) -> Result<Vec<u8>, E2eeError> {
        let bundle = KeyPackage::builder()
            .mark_as_last_resort()
            // its leaf says it knows the extension it carries
            .leaf_node_capabilities(Capabilities::new(
                None,
                None,
                Some(&[ExtensionType::LastResort]),
                None,
                None,
            ))
            .build(
                CIPHERSUITE,
                &self.provider,
                &self.signer,
                self.credential.clone(),
            )
            .map_err(crypto)?;
        bundle
            .key_package()
            .tls_serialize_detached()
            .map_err(crypto)
    }

    fn create_config() -> MlsGroupCreateConfig {
        MlsGroupCreateConfig::builder()
            .ciphersuite(CIPHERSUITE)
            // the joiner gets the tree with the Welcome: no extra fetch
            .use_ratchet_tree_extension(true)
            // message lengths are rounded up, so a ciphertext says less
            .padding_size(PADDING)
            // a message sent just before a member change still opens after it
            .max_past_epochs(PAST_EPOCHS)
            .build()
    }

    fn join_config() -> MlsGroupJoinConfig {
        MlsGroupJoinConfig::builder()
            .use_ratchet_tree_extension(true)
            .padding_size(PADDING)
            .max_past_epochs(PAST_EPOCHS)
            .build()
    }

    fn group(&self, group_id: &[u8]) -> Result<&MlsGroup, E2eeError> {
        self.groups.get(group_id).ok_or(E2eeError::NoGroup)
    }

    /// Whether this device is a member of the group
    pub fn has_group(&self, group_id: &[u8]) -> bool {
        self.groups.contains_key(group_id)
    }

    /// The group's epoch (the server's epoch for the chat)
    pub fn epoch(&self, group_id: &[u8]) -> Result<u64, E2eeError> {
        Ok(self.group(group_id)?.epoch().as_u64())
    }

    /// The identities of the group's members ("<user id>:<session id>")
    pub fn members(&self, group_id: &[u8]) -> Result<Vec<Vec<u8>>, E2eeError> {
        Ok(self
            .group(group_id)?
            .members()
            .map(|member| identity_of(&member.credential))
            .collect())
    }

    /// This device's identity
    pub fn identity(&self) -> &[u8] {
        &self.identity
    }

    /// Start a group (a chat) with the given id
    pub fn create_group(&mut self, group_id: &[u8]) -> Result<(), E2eeError> {
        if self.groups.contains_key(group_id) {
            return Err(E2eeError::Crypto("the group exists".into()));
        }
        let group = MlsGroup::new_with_group_id(
            &self.provider,
            &self.signer,
            &Self::create_config(),
            GroupId::from_slice(group_id),
            self.credential.clone(),
        )
        .map_err(crypto)?;
        self.groups.insert(group_id.to_vec(), group);
        Ok(())
    }

    /// Prepare a commit that adds devices (by their KeyPackages) and removes
    /// members (by identity). Nothing changes until [`Device::confirm`]: if
    /// the server refuses the commit, [`Device::discard`] forgets it
    pub fn change(
        &mut self,
        group_id: &[u8],
        key_packages: &[Vec<u8>],
        remove: &[Vec<u8>],
    ) -> Result<Change, E2eeError> {
        let mut packages = Vec::new();
        for bytes in key_packages {
            let package =
                KeyPackageIn::tls_deserialize_exact(bytes).map_err(|_| E2eeError::Malformed)?;
            packages.push(
                package
                    .validate(self.provider.crypto(), ProtocolVersion::Mls10)
                    .map_err(crypto)?,
            );
        }
        let provider = &self.provider;
        let signer = &self.signer;
        let group = self.groups.get_mut(group_id).ok_or(E2eeError::NoGroup)?;
        let own = group.own_leaf_index();
        let removed: Vec<LeafNodeIndex> = group
            .members()
            .filter(|member| {
                member.index != own && remove.contains(&identity_of(&member.credential))
            })
            .map(|member| member.index)
            .collect();
        if packages.is_empty() && removed.is_empty() {
            return Err(E2eeError::Crypto("nothing to change".into()));
        }
        let bundle = group
            .commit_builder()
            .propose_adds(packages)
            .propose_removals(removed)
            .load_psks(provider.storage())
            .map_err(crypto)?
            // the GroupInfo of the new epoch goes with the commit, so a new
            // session of someone in the chat can join by itself
            .use_ratchet_tree_extension(true)
            .build(provider.rand(), provider.crypto(), signer, |_| true)
            .map_err(crypto)?
            .stage_commit(provider)
            .map_err(crypto)?;
        let welcome = match bundle.to_welcome_msg() {
            Some(welcome) => Some(welcome.tls_serialize_detached().map_err(crypto)?),
            None => None,
        };
        Ok(Change {
            commit: bundle.commit().tls_serialize_detached().map_err(crypto)?,
            welcome,
            group_info: group_info_of(bundle.group_info())?,
        })
    }

    /// An empty commit that only renews this device's keys (an MLS
    /// self-update): a new epoch, so a new call key. Made when a call starts,
    /// so no call uses the key of an earlier one. Counts only after `confirm`
    pub fn refresh(&mut self, group_id: &[u8]) -> Result<Change, E2eeError> {
        let provider = &self.provider;
        let signer = &self.signer;
        let group = self.groups.get_mut(group_id).ok_or(E2eeError::NoGroup)?;
        let bundle = group
            .commit_builder()
            .force_self_update(true)
            .load_psks(provider.storage())
            .map_err(crypto)?
            // the GroupInfo of the new epoch goes with it, as with `change`
            .use_ratchet_tree_extension(true)
            .build(provider.rand(), provider.crypto(), signer, |_| true)
            .map_err(crypto)?
            .stage_commit(provider)
            .map_err(crypto)?;
        Ok(Change {
            commit: bundle.commit().tls_serialize_detached().map_err(crypto)?,
            welcome: None,
            group_info: group_info_of(bundle.group_info())?,
        })
    }

    /// The server accepted the prepared commit: apply it
    pub fn confirm(&mut self, group_id: &[u8]) -> Result<(), E2eeError> {
        let provider = &self.provider;
        let group = self.groups.get_mut(group_id).ok_or(E2eeError::NoGroup)?;
        group.merge_pending_commit(provider).map_err(crypto)?;
        self.unconfirmed.remove(group_id);
        Ok(())
    }

    /// The server refused the prepared commit: forget it. A group that was
    /// only just created or joined from outside (never accepted) is dropped
    pub fn discard(&mut self, group_id: &[u8]) -> Result<(), E2eeError> {
        let Some(group) = self.groups.get_mut(group_id) else {
            return Ok(());
        };
        if group.epoch().as_u64() == 0 || self.unconfirmed.remove(group_id) {
            return self.forget(group_id);
        }
        group
            .clear_pending_commit(self.provider.storage())
            .map_err(crypto)
    }

    /// Leave the group on this device only (after being removed, or when
    /// the chat is gone)
    pub fn forget(&mut self, group_id: &[u8]) -> Result<(), E2eeError> {
        if let Some(mut group) = self.groups.remove(group_id) {
            group.delete(self.provider.storage()).map_err(crypto)?;
        }
        Ok(())
    }

    /// A signed GroupInfo with the tree: lets a device of the chat's people
    /// join by itself ([`Device::join_external`]). Kept by the server
    pub fn group_info(&self, group_id: &[u8]) -> Result<Vec<u8>, E2eeError> {
        let group = self.group(group_id)?;
        group
            .export_group_info(self.provider.crypto(), &self.signer, true)
            .map_err(crypto)?
            .tls_serialize_detached()
            .map_err(crypto)
    }

    /// Add devices by their KeyPackages and apply it at once (tests and the
    /// first commit of a group)
    pub fn add(
        &mut self,
        group_id: &[u8],
        key_packages: &[Vec<u8>],
    ) -> Result<(Vec<u8>, Vec<u8>), E2eeError> {
        let change = self.change(group_id, key_packages, &[])?;
        self.confirm(group_id)?;
        Ok((change.commit, change.welcome.ok_or(E2eeError::Malformed)?))
    }

    /// Join a group from a Welcome; returns the group id
    pub fn join(&mut self, welcome: &[u8]) -> Result<Vec<u8>, E2eeError> {
        self.join_as(None, welcome)
    }

    /// [`Device::join`], for a Welcome that came for the chat `expected`: one
    /// for another group is refused, and so is one for a group this device
    /// already has (it is forgotten first, or joined again from outside).
    pub fn join_as(
        &mut self,
        expected: Option<&[u8]>,
        welcome: &[u8],
    ) -> Result<Vec<u8>, E2eeError> {
        let message =
            MlsMessageIn::tls_deserialize_exact(welcome).map_err(|_| E2eeError::Malformed)?;
        let MlsMessageBodyIn::Welcome(welcome) = message.extract() else {
            return Err(E2eeError::Malformed);
        };
        let staged =
            StagedWelcome::new_from_welcome(&self.provider, &Self::join_config(), welcome, None)
                .map_err(|error| match error {
                    WelcomeError::GroupAlreadyExists => E2eeError::OtherGroup,
                    error => crypto(error),
                })?;
        // looked at before anything is stored under the group's name
        let id = staged.group_context().group_id().as_slice().to_vec();
        if expected.is_some_and(|expected| expected != id) {
            return Err(E2eeError::OtherGroup);
        }
        let group = staged.into_group(&self.provider).map_err(crypto)?;
        self.groups.insert(id.clone(), group);
        Ok(id)
    }

    /// Join a group by itself from its GroupInfo (a new session of someone
    /// in the chat). Returns (group id, the external commit to send). Like
    /// [`Device::change`], it counts only once [`Device::confirm`]ed
    pub fn join_external(&mut self, group_info: &[u8]) -> Result<(Vec<u8>, Vec<u8>), E2eeError> {
        let (id, change) = self.join_external_with_info(group_info)?;
        Ok((id, change.commit))
    }

    /// [`Device::join_external`], with the GroupInfo of the epoch it starts
    pub fn join_external_with_info(
        &mut self,
        group_info: &[u8],
    ) -> Result<(Vec<u8>, Change), E2eeError> {
        self.join_external_as(None, group_info)
    }

    /// [`Device::join_external_with_info`], for a GroupInfo asked for the chat
    /// `expected`: one of another group is refused and changes nothing
    pub fn join_external_as(
        &mut self,
        expected: Option<&[u8]>,
        group_info: &[u8],
    ) -> Result<(Vec<u8>, Change), E2eeError> {
        let message =
            MlsMessageIn::tls_deserialize_exact(group_info).map_err(|_| E2eeError::Malformed)?;
        let MlsMessageBodyIn::GroupInfo(info) = message.extract() else {
            return Err(E2eeError::Malformed);
        };
        let id = info.group_id().as_slice().to_vec();
        if expected.is_some_and(|expected| expected != id) {
            return Err(E2eeError::OtherGroup);
        }
        if let Some(mut old) = self.groups.remove(&id) {
            let _ = old.delete(self.provider.storage());
        }
        let (group, bundle) = MlsGroup::external_commit_builder()
            .with_config(Self::join_config())
            .build_group(&self.provider, info, self.credential.clone())
            .map_err(crypto)?
            .load_psks(self.provider.storage())
            .map_err(crypto)?
            .build(
                self.provider.rand(),
                self.provider.crypto(),
                &self.signer,
                |_| true,
            )
            .map_err(crypto)?
            .finalize(&self.provider)
            .map_err(crypto)?;
        let commit = bundle.commit().tls_serialize_detached().map_err(crypto)?;
        let info = group_info_of(bundle.group_info())?;
        self.groups.insert(id.clone(), group);
        self.unconfirmed.insert(id.clone());
        Ok((
            id,
            Change {
                commit,
                welcome: None,
                group_info: info,
            },
        ))
    }

    /// Encrypt a chat message for the group
    pub fn encrypt(&mut self, group_id: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, E2eeError> {
        let provider = &self.provider;
        let signer = &self.signer;
        let group = self.groups.get_mut(group_id).ok_or(E2eeError::NoGroup)?;
        let message = group
            .create_message(provider, signer, plaintext)
            .map_err(crypto)?;
        message.tls_serialize_detached().map_err(crypto)
    }

    /// Read an incoming MLS message (a chat message or a commit)
    pub fn read(&mut self, group_id: &[u8], bytes: &[u8]) -> Result<Incoming, E2eeError> {
        let message =
            MlsMessageIn::tls_deserialize_exact(bytes).map_err(|_| E2eeError::Malformed)?;
        let protocol = message
            .try_into_protocol_message()
            .map_err(|_| E2eeError::Malformed)?;
        let provider = &self.provider;
        let group = self.groups.get_mut(group_id).ok_or(E2eeError::NoGroup)?;
        let processed = group.process_message(provider, protocol).map_err(crypto)?;
        let sender = identity_of(processed.credential());
        match processed.into_content() {
            ProcessedMessageContent::ApplicationMessage(message) => Ok(Incoming::Text {
                sender,
                text: message.into_bytes(),
            }),
            ProcessedMessageContent::StagedCommitMessage(staged) => {
                group
                    .merge_staged_commit(provider, *staged)
                    .map_err(crypto)?;
                if !group.is_active() {
                    // this device was removed
                    self.forget(group_id)?;
                    return Ok(Incoming::Removed);
                }
                Ok(Incoming::Changed)
            }
            _ => Ok(Incoming::Changed),
        }
    }

    /// The key for this chat's call at the current epoch (changes with every
    /// join and leave)
    pub fn call_key(&self, group_id: &[u8]) -> Result<Vec<u8>, E2eeError> {
        let group = self.group(group_id)?;
        group
            .export_secret(self.provider.crypto(), CALL_KEY_LABEL, group_id, 32)
            .map_err(crypto)
    }

    /// A number both people of a chat can compare: the same on every device
    /// of the group at one epoch (from the MLS epoch authenticator)
    pub fn safety_code(&self, group_id: &[u8]) -> Result<Vec<u8>, E2eeError> {
        Ok(self
            .group(group_id)?
            .epoch_authenticator()
            .as_slice()
            .to_vec())
    }
}

/// A prepared commit
pub struct Change {
    pub commit: Vec<u8>,
    /// For the added devices, if any
    pub welcome: Option<Vec<u8>>,
    /// The signed GroupInfo of the epoch the commit starts
    pub group_info: Option<Vec<u8>>,
}

fn group_info_of(info: Option<&GroupInfo>) -> Result<Option<Vec<u8>>, E2eeError> {
    match info {
        Some(info) => Ok(Some(
            MlsMessageOut::from(info.clone())
                .tls_serialize_detached()
                .map_err(crypto)?,
        )),
        None => Ok(None),
    }
}

fn identity_of(credential: &Credential) -> Vec<u8> {
    BasicCredential::try_from(credential.clone())
        .map(|basic| basic.identity().to_vec())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAT: &[u8] = b"01DMCHANNEL";

    #[test]
    fn a_last_resort_key_package_lets_a_device_in_more_than_once() {
        let mut a = Device::new(b"a:D1").unwrap();
        let b = Device::new(b"b:D2").unwrap();
        let last = b.last_resort_key_package().unwrap();
        // the device is saved and opened again between the two
        let mut b = Device::restore(&b.export_state()).unwrap();

        a.create_group(CHAT).unwrap();
        let (_, welcome) = a.add(CHAT, &[last.clone()]).unwrap();
        assert_eq!(b.join(&welcome).unwrap(), CHAT);
        let mut b = Device::restore(&b.export_state()).unwrap();

        const OTHER: &[u8] = b"01OTHERGROUP";
        a.create_group(OTHER).unwrap();
        let (_, welcome) = a.add(OTHER, &[last]).unwrap();
        assert_eq!(b.join(&welcome).unwrap(), OTHER);
        let sealed = a.encrypt(OTHER, b"again").unwrap();
        assert_eq!(
            b.read(OTHER, &sealed).unwrap(),
            Incoming::Text {
                sender: b"a:D1".to_vec(),
                text: b"again".to_vec()
            }
        );

        // a regular one is single use
        let mut c = Device::new(b"c:D3").unwrap();
        let once = c.key_package().unwrap();
        const THIRD: &[u8] = b"01THIRDGROUP";
        const FOURTH: &[u8] = b"01FOURTHGROUP";
        a.create_group(THIRD).unwrap();
        a.create_group(FOURTH).unwrap();
        let (_, first) = a.add(THIRD, &[once.clone()]).unwrap();
        let (_, second) = a.add(FOURTH, &[once]).unwrap();
        c.join(&first).unwrap();
        assert!(c.join(&second).is_err());
    }

    #[test]
    fn an_invitation_never_takes_the_place_of_a_chat() {
        const OTHER: &[u8] = b"01STRANGER";
        let mut layla = Device::new(b"layla:s1").unwrap();
        let mut omar = Device::new(b"omar:s1").unwrap();
        layla.create_group(CHAT).unwrap();
        let (_, welcome) = layla.add(CHAT, &[omar.key_package().unwrap()]).unwrap();
        omar.join_as(Some(CHAT), &welcome).unwrap();

        // a stranger's group under the same name, sent for the stranger's own
        // chat and for this one
        let forged = |omar: &Device, name: &[u8]| {
            let mut stranger = Device::new(name).unwrap();
            stranger.create_group(CHAT).unwrap();
            stranger
                .add(CHAT, &[omar.key_package().unwrap()])
                .unwrap()
                .1
        };
        let first = forged(&omar, b"stranger:s1");
        assert!(matches!(
            omar.join_as(Some(OTHER), &first),
            Err(E2eeError::OtherGroup)
        ));
        let second = forged(&omar, b"stranger:s2");
        assert!(matches!(
            omar.join_as(Some(CHAT), &second),
            Err(E2eeError::OtherGroup)
        ));

        // a chat this device has no group of: nothing is stored under either name
        let mut mina = Device::new(b"mina:s1").unwrap();
        let swapped = forged(&mina, b"stranger:s3");
        assert!(matches!(
            mina.join_as(Some(OTHER), &swapped),
            Err(E2eeError::OtherGroup)
        ));
        let mut mina = Device::restore(&mina.export_state()).unwrap();
        assert!(!mina.has_group(CHAT) && !mina.has_group(OTHER));
        // so the real invitation still works
        let (joined, welcome) = layla.add(CHAT, &[mina.key_package().unwrap()]).unwrap();
        assert_eq!(mina.join_as(Some(CHAT), &welcome).unwrap(), CHAT);

        // the chat goes on, also after a restart
        let mut omar = Device::restore(&omar.export_state()).unwrap();
        omar.read(CHAT, &joined).unwrap();
        let sealed = layla.encrypt(CHAT, b"still us").unwrap();
        assert_eq!(
            omar.read(CHAT, &sealed).unwrap(),
            Incoming::Text {
                sender: b"layla:s1".to_vec(),
                text: b"still us".to_vec()
            }
        );
    }

    #[test]
    fn a_device_with_an_old_copy_comes_back_from_outside() {
        let mut layla = Device::new(b"layla:s1").unwrap();
        let mut omar = Device::new(b"omar:s1").unwrap();
        layla.create_group(CHAT).unwrap();
        let (_, welcome) = layla.add(CHAT, &[omar.key_package().unwrap()]).unwrap();
        omar.join_as(Some(CHAT), &welcome).unwrap();
        layla.change(CHAT, &[], &[b"omar:s1".to_vec()]).unwrap();
        layla.confirm(CHAT).unwrap();
        // never saw its removal: an invitation does not replace the old copy,
        // the chat's own GroupInfo does
        let (_, welcome) = layla.add(CHAT, &[omar.key_package().unwrap()]).unwrap();
        assert!(matches!(
            omar.join_as(Some(CHAT), &welcome),
            Err(E2eeError::OtherGroup)
        ));
        let info = layla.group_info(CHAT).unwrap();
        let (_, change) = omar.join_external_as(Some(CHAT), &info).unwrap();
        omar.confirm(CHAT).unwrap();
        layla.read(CHAT, &change.commit).unwrap();
        assert_eq!(omar.epoch(CHAT).unwrap(), layla.epoch(CHAT).unwrap());
    }

    #[test]
    fn group_info_of_another_chat_changes_nothing() {
        const OTHER: &[u8] = b"01STRANGER";
        let mut layla = Device::new(b"layla:s1").unwrap();
        let mut omar = Device::new(b"omar:s1").unwrap();
        layla.create_group(CHAT).unwrap();
        let (_, welcome) = layla.add(CHAT, &[omar.key_package().unwrap()]).unwrap();
        omar.join_as(Some(CHAT), &welcome).unwrap();

        let info = layla.group_info(CHAT).unwrap();
        assert!(matches!(
            omar.join_external_as(Some(OTHER), &info),
            Err(E2eeError::OtherGroup)
        ));
        let sealed = layla.encrypt(CHAT, b"still us").unwrap();
        assert!(matches!(
            omar.read(CHAT, &sealed).unwrap(),
            Incoming::Text { .. }
        ));
    }

    #[test]
    fn two_people_talk_and_share_a_call_key() {
        let mut layla = Device::new(b"layla:s1").unwrap();
        let mut omar = Device::new(b"omar:s1").unwrap();

        layla.create_group(CHAT).unwrap();
        let (_commit, welcome) = layla.add(CHAT, &[omar.key_package().unwrap()]).unwrap();
        assert_eq!(omar.join(&welcome).unwrap(), CHAT);

        let text = "مرحبا Omar".as_bytes();
        let sealed = layla.encrypt(CHAT, text).unwrap();
        // the relay sees only ciphertext
        assert!(!sealed.windows(text.len()).any(|w| w == text));
        assert_eq!(
            omar.read(CHAT, &sealed).unwrap(),
            Incoming::Text {
                sender: b"layla:s1".to_vec(),
                text: text.to_vec()
            }
        );

        let back = omar.encrypt(CHAT, b"hi Layla").unwrap();
        assert_eq!(
            layla.read(CHAT, &back).unwrap(),
            Incoming::Text {
                sender: b"omar:s1".to_vec(),
                text: b"hi Layla".to_vec()
            }
        );

        assert_eq!(layla.call_key(CHAT).unwrap(), omar.call_key(CHAT).unwrap());
        assert_eq!(layla.call_key(CHAT).unwrap().len(), 32);
    }

    #[test]
    fn a_new_member_changes_the_call_key_and_cannot_read_the_past() {
        let mut a = Device::new(b"a:s1").unwrap();
        let mut b = Device::new(b"b:s1").unwrap();
        let mut c = Device::new(b"c:s1").unwrap();
        a.create_group(CHAT).unwrap();
        let (_, welcome) = a.add(CHAT, &[b.key_package().unwrap()]).unwrap();
        b.join(&welcome).unwrap();
        let before = a.encrypt(CHAT, b"before c").unwrap();
        b.read(CHAT, &before).unwrap();
        let old_key = b.call_key(CHAT).unwrap();

        let (commit, welcome) = a.add(CHAT, &[c.key_package().unwrap()]).unwrap();
        assert_eq!(b.read(CHAT, &commit).unwrap(), Incoming::Changed);
        c.join(&welcome).unwrap();
        assert_ne!(old_key, b.call_key(CHAT).unwrap());
        assert_eq!(b.call_key(CHAT).unwrap(), c.call_key(CHAT).unwrap());
        // a message from before c joined is not readable by c
        assert!(c.read(CHAT, &before).is_err());
    }

    #[test]
    fn a_refresh_gives_a_new_call_key_to_everyone() {
        let mut a = Device::new(b"a:s1").unwrap();
        let mut b = Device::new(b"b:s1").unwrap();
        a.create_group(CHAT).unwrap();
        let (_, welcome) = a.add(CHAT, &[b.key_package().unwrap()]).unwrap();
        b.join(&welcome).unwrap();
        let old = a.call_key(CHAT).unwrap();
        let epoch = a.epoch(CHAT).unwrap();

        let change = b.refresh(CHAT).unwrap();
        assert!(change.welcome.is_none());
        assert!(change.group_info.is_some());
        b.confirm(CHAT).unwrap();
        assert_eq!(a.read(CHAT, &change.commit).unwrap(), Incoming::Changed);
        assert_eq!(a.epoch(CHAT).unwrap(), epoch + 1);
        assert_ne!(old, a.call_key(CHAT).unwrap());
        assert_eq!(a.call_key(CHAT).unwrap(), b.call_key(CHAT).unwrap());
        // the members stay the same
        assert_eq!(a.members(CHAT).unwrap().len(), 2);
    }

    #[test]
    fn a_tampered_message_is_refused() {
        let mut a = Device::new(b"a:s1").unwrap();
        let mut b = Device::new(b"b:s1").unwrap();
        a.create_group(CHAT).unwrap();
        let (_, welcome) = a.add(CHAT, &[b.key_package().unwrap()]).unwrap();
        b.join(&welcome).unwrap();
        let mut sealed = a.encrypt(CHAT, b"pay 10").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 0x01;
        assert!(b.read(CHAT, &sealed).is_err());
    }
    #[test]
    fn a_session_survives_lock_server_and_passkey_unlock() {
        use crate::bundle::*;
        let mut layla = Device::new(b"layla:s1").unwrap();
        let mut omar = Device::new(b"omar:s1").unwrap();
        layla.create_group(CHAT).unwrap();
        let (_, welcome) = layla.add(CHAT, &[omar.key_package().unwrap()]).unwrap();
        omar.join(&welcome).unwrap();
        omar.read(CHAT, &layla.encrypt(CHAT, b"one").unwrap())
            .unwrap();

        // switching encryption on: BK, wrapped by the passkey and the words
        let bk = BundleKey::generate();
        let prf = [42u8; 32];
        let passkey_wrap = wrap_with_passkey(&bk, "01LAYLA", b"cred", &prf);
        let words = new_recovery_words();
        let recovery_wrap = wrap_with_recovery(&bk, "01LAYLA", &words).unwrap();
        // what the server keeps: only locked bytes
        let on_server = lock_state(&bk, "01LAYLA", "s1", &layla.export_state());
        let call_key = layla.call_key(CHAT).unwrap();
        assert!(!on_server
            .windows(call_key.len())
            .any(|w| w == &call_key[..]));
        drop(layla);
        drop(bk);

        // next visit: touch the passkey, unlock, keep talking
        let bk = unwrap_with_passkey("01LAYLA", b"cred", &prf, &passkey_wrap).unwrap();
        let mut layla =
            Device::restore(&unlock_state(&bk, "01LAYLA", "s1", &on_server).unwrap()).unwrap();
        assert_eq!(layla.call_key(CHAT).unwrap(), call_key);
        assert_eq!(
            omar.read(CHAT, &layla.encrypt(CHAT, b"two").unwrap())
                .unwrap(),
            Incoming::Text {
                sender: b"layla:s1".to_vec(),
                text: b"two".to_vec()
            }
        );
        assert_eq!(
            layla
                .read(CHAT, &omar.encrypt(CHAT, b"three").unwrap())
                .unwrap(),
            Incoming::Text {
                sender: b"omar:s1".to_vec(),
                text: b"three".to_vec()
            }
        );

        // or: lost passkey, the words open the same state
        let bk = unwrap_with_recovery("01LAYLA", &words, &recovery_wrap).unwrap();
        assert!(unlock_state(&bk, "01LAYLA", "s1", &on_server).is_ok());
    }

    #[test]
    fn broken_state_is_refused_not_trusted() {
        let device = Device::new(b"a:s1").unwrap();
        let state = device.export_state();
        assert!(Device::restore(&state[..state.len() - 1]).is_err());
        assert!(Device::restore(&[]).is_err());
        let mut longer = state.to_vec();
        longer.push(0);
        assert!(Device::restore(&longer).is_err());
    }

    #[test]
    fn a_refused_commit_changes_nothing_and_a_late_one_catches_up() {
        let mut a = Device::new(b"a:s1").unwrap();
        let mut b = Device::new(b"b:s1").unwrap();
        let c = Device::new(b"c:s1").unwrap();
        a.create_group(CHAT).unwrap();
        let (_, welcome) = a.add(CHAT, &[b.key_package().unwrap()]).unwrap();
        b.join(&welcome).unwrap();
        assert_eq!(a.epoch(CHAT).unwrap(), 1);

        // both try to add c at epoch 1; the server takes a's
        let kp1 = c.key_package().unwrap();
        let kp2 = c.key_package().unwrap();
        let from_a = a.change(CHAT, &[kp1], &[]).unwrap();
        let _from_b = b.change(CHAT, &[kp2], &[]).unwrap();
        a.confirm(CHAT).unwrap();
        b.discard(CHAT).unwrap();
        assert_eq!(b.epoch(CHAT).unwrap(), 1);
        assert_eq!(b.read(CHAT, &from_a.commit).unwrap(), Incoming::Changed);
        assert_eq!(b.epoch(CHAT).unwrap(), 2);
        assert_eq!(a.members(CHAT).unwrap().len(), 3);
        assert_eq!(b.members(CHAT).unwrap(), a.members(CHAT).unwrap());
        assert_eq!(a.safety_code(CHAT).unwrap(), b.safety_code(CHAT).unwrap());
    }

    #[test]
    fn a_removed_device_learns_it_and_reads_nothing_after() {
        let mut a = Device::new(b"a:s1").unwrap();
        let mut b = Device::new(b"b:s1").unwrap();
        let mut b2 = Device::new(b"b:s2").unwrap();
        a.create_group(CHAT).unwrap();
        let (commit, welcome) = a
            .add(CHAT, &[b.key_package().unwrap(), b2.key_package().unwrap()])
            .unwrap();
        let _ = commit;
        b.join(&welcome).unwrap();
        b2.join(&welcome).unwrap();
        let change = a.change(CHAT, &[], &[b"b:s2".to_vec()]).unwrap();
        assert!(change.welcome.is_none());
        a.confirm(CHAT).unwrap();
        assert_eq!(b.read(CHAT, &change.commit).unwrap(), Incoming::Changed);
        assert_eq!(b2.read(CHAT, &change.commit).unwrap(), Incoming::Removed);
        assert!(!b2.has_group(CHAT));
        let after = a.encrypt(CHAT, b"after").unwrap();
        assert!(b2.read(CHAT, &after).is_err());
        assert_eq!(
            b.read(CHAT, &after).unwrap(),
            Incoming::Text {
                sender: b"a:s1".to_vec(),
                text: b"after".to_vec()
            }
        );
    }

    #[test]
    fn a_new_session_joins_by_itself_from_the_group_info() {
        let mut a = Device::new(b"a:s1").unwrap();
        let mut b = Device::new(b"b:s1").unwrap();
        a.create_group(CHAT).unwrap();
        let (_, welcome) = a.add(CHAT, &[b.key_package().unwrap()]).unwrap();
        b.join(&welcome).unwrap();
        let info = a.group_info(CHAT).unwrap();

        let mut b2 = Device::new(b"b:s2").unwrap();
        let (id, commit) = b2.join_external(&info).unwrap();
        assert_eq!(id, CHAT);
        b2.confirm(CHAT).unwrap();
        assert_eq!(a.read(CHAT, &commit).unwrap(), Incoming::Changed);
        assert_eq!(b.read(CHAT, &commit).unwrap(), Incoming::Changed);
        let hello = b2.encrypt(CHAT, b"from the new tab").unwrap();
        assert_eq!(
            a.read(CHAT, &hello).unwrap(),
            Incoming::Text {
                sender: b"b:s2".to_vec(),
                text: b"from the new tab".to_vec()
            }
        );
        assert_eq!(a.call_key(CHAT).unwrap(), b2.call_key(CHAT).unwrap());

        // a refused external join leaves nothing behind
        let mut b3 = Device::new(b"b:s3").unwrap();
        b3.join_external(&info).unwrap();
        b3.discard(CHAT).unwrap();
        assert!(!b3.has_group(CHAT));
    }

    #[test]
    fn every_commit_carries_a_group_info_new_sessions_can_join_from() {
        let mut a = Device::new(b"a:s1").unwrap();
        let mut b = Device::new(b"b:s1").unwrap();
        a.create_group(CHAT).unwrap();
        let change = a.change(CHAT, &[b.key_package().unwrap()], &[]).unwrap();
        a.confirm(CHAT).unwrap();
        b.join(&change.welcome.unwrap()).unwrap();
        let info = change.group_info.expect("a commit carries its GroupInfo");

        // a new session joins from the commit's GroupInfo, and its own
        // external commit carries the next one
        let mut b2 = Device::new(b"b:s2").unwrap();
        let (_, joined) = b2.join_external_with_info(&info).unwrap();
        b2.confirm(CHAT).unwrap();
        a.read(CHAT, &joined.commit).unwrap();
        b.read(CHAT, &joined.commit).unwrap();
        let next = joined
            .group_info
            .expect("an external commit carries its GroupInfo");

        let mut b3 = Device::new(b"b:s3").unwrap();
        let (_, joined) = b3.join_external_with_info(&next).unwrap();
        b3.confirm(CHAT).unwrap();
        for device in [&mut a, &mut b, &mut b2] {
            assert_eq!(
                device.read(CHAT, &joined.commit).unwrap(),
                Incoming::Changed
            );
        }
        let hello = b3.encrypt(CHAT, b"third tab").unwrap();
        for device in [&mut a, &mut b, &mut b2] {
            assert_eq!(
                device.read(CHAT, &hello).unwrap(),
                Incoming::Text {
                    sender: b"b:s3".to_vec(),
                    text: b"third tab".to_vec()
                }
            );
        }
    }

    #[test]
    fn state_with_groups_survives_export_and_restore() {
        let mut a = Device::new(b"a:s1").unwrap();
        let mut b = Device::new(b"b:s1").unwrap();
        a.create_group(CHAT).unwrap();
        let (_, welcome) = a.add(CHAT, &[b.key_package().unwrap()]).unwrap();
        b.join(&welcome).unwrap();
        let mut b = Device::restore(&b.export_state()).unwrap();
        assert_eq!(b.epoch(CHAT).unwrap(), 1);
        let m = a.encrypt(CHAT, b"x").unwrap();
        assert!(matches!(b.read(CHAT, &m).unwrap(), Incoming::Text { .. }));
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm;
