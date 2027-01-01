//! The interface the web client's Worker calls (wasm-bindgen).

use wasm_bindgen::prelude::*;

fn js(error: crate::E2eeError) -> JsError {
    JsError::new(&error.to_string())
}

#[wasm_bindgen(js_name = Device)]
pub struct WasmDevice(crate::Device);

#[wasm_bindgen(js_class = Device)]
impl WasmDevice {
    #[wasm_bindgen(constructor)]
    pub fn new(identity: &[u8]) -> Result<WasmDevice, JsError> {
        crate::Device::new(identity).map(WasmDevice).map_err(js)
    }

    #[wasm_bindgen(js_name = keyPackage)]
    pub fn key_package(&self) -> Result<Vec<u8>, JsError> {
        self.0.key_package().map_err(js)
    }

    #[wasm_bindgen(js_name = lastResortKeyPackage)]
    pub fn last_resort_key_package(&self) -> Result<Vec<u8>, JsError> {
        self.0.last_resort_key_package().map_err(js)
    }

    #[wasm_bindgen(js_name = createGroup)]
    pub fn create_group(&mut self, group_id: &[u8]) -> Result<(), JsError> {
        self.0.create_group(group_id).map_err(js)
    }

    pub fn identity(&self) -> Vec<u8> {
        self.0.identity().to_vec()
    }

    #[wasm_bindgen(js_name = hasGroup)]
    pub fn has_group(&self, group_id: &[u8]) -> bool {
        self.0.has_group(group_id)
    }

    /// The group's epoch, as a number
    pub fn epoch(&self, group_id: &[u8]) -> Result<f64, JsError> {
        self.0.epoch(group_id).map(|epoch| epoch as f64).map_err(js)
    }

    /// The members' identities (Uint8Array each)
    pub fn members(&self, group_id: &[u8]) -> Result<js_sys::Array, JsError> {
        let out = js_sys::Array::new();
        for member in self.0.members(group_id).map_err(js)? {
            out.push(&js_sys::Uint8Array::from(&member[..]));
        }
        Ok(out)
    }

    /// Prepare a commit: add devices by KeyPackage, remove members by
    /// identity. Returns [commit, welcome or undefined, GroupInfo of the new
    /// epoch or undefined]; it counts only
    /// after `confirm`, `discard` forgets it
    pub fn change(
        &mut self,
        group_id: &[u8],
        key_packages: js_sys::Array,
        remove: js_sys::Array,
    ) -> Result<js_sys::Array, JsError> {
        let packages: Vec<Vec<u8>> = key_packages
            .iter()
            .map(|item| js_sys::Uint8Array::new(&item).to_vec())
            .collect();
        let removed: Vec<Vec<u8>> = remove
            .iter()
            .map(|item| js_sys::Uint8Array::new(&item).to_vec())
            .collect();
        let change = self.0.change(group_id, &packages, &removed).map_err(js)?;
        let out = js_sys::Array::new();
        out.push(&js_sys::Uint8Array::from(&change.commit[..]));
        match change.welcome {
            Some(welcome) => out.push(&js_sys::Uint8Array::from(&welcome[..])),
            None => out.push(&JsValue::UNDEFINED),
        };
        match change.group_info {
            Some(info) => out.push(&js_sys::Uint8Array::from(&info[..])),
            None => out.push(&JsValue::UNDEFINED),
        };
        Ok(out)
    }

    /// An empty commit that renews this device's keys (a new epoch, so a new
    /// call key). Returns [commit, GroupInfo of the new epoch or undefined];
    /// it counts only after `confirm`
    pub fn refresh(&mut self, group_id: &[u8]) -> Result<js_sys::Array, JsError> {
        let change = self.0.refresh(group_id).map_err(js)?;
        let out = js_sys::Array::new();
        out.push(&js_sys::Uint8Array::from(&change.commit[..]));
        match change.group_info {
            Some(info) => out.push(&js_sys::Uint8Array::from(&info[..])),
            None => out.push(&JsValue::UNDEFINED),
        };
        Ok(out)
    }

    pub fn confirm(&mut self, group_id: &[u8]) -> Result<(), JsError> {
        self.0.confirm(group_id).map_err(js)
    }

    pub fn discard(&mut self, group_id: &[u8]) -> Result<(), JsError> {
        self.0.discard(group_id).map_err(js)
    }

    pub fn forget(&mut self, group_id: &[u8]) -> Result<(), JsError> {
        self.0.forget(group_id).map_err(js)
    }

    #[wasm_bindgen(js_name = groupInfo)]
    pub fn group_info(&self, group_id: &[u8]) -> Result<Vec<u8>, JsError> {
        self.0.group_info(group_id).map_err(js)
    }

    /// `group_id`: the chat the Welcome was delivered for
    pub fn join(&mut self, group_id: &[u8], welcome: &[u8]) -> Result<Vec<u8>, JsError> {
        self.0.join_as(Some(group_id), welcome).map_err(js)
    }

    /// `group_id`: the chat the GroupInfo was asked for.
    /// Returns [group id, commit, GroupInfo of the new epoch | undefined]
    #[wasm_bindgen(js_name = joinExternal)]
    pub fn join_external(
        &mut self,
        group_id: &[u8],
        group_info: &[u8],
    ) -> Result<js_sys::Array, JsError> {
        let (id, change) = self
            .0
            .join_external_as(Some(group_id), group_info)
            .map_err(js)?;
        let out = js_sys::Array::new();
        out.push(&js_sys::Uint8Array::from(&id[..]));
        out.push(&js_sys::Uint8Array::from(&change.commit[..]));
        match change.group_info {
            Some(info) => out.push(&js_sys::Uint8Array::from(&info[..])),
            None => out.push(&JsValue::UNDEFINED),
        };
        Ok(out)
    }

    pub fn encrypt(&mut self, group_id: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, JsError> {
        self.0.encrypt(group_id, plaintext).map_err(js)
    }

    /// `{ kind: "text", sender, text }`, `{ kind: "changed" }` or
    /// `{ kind: "removed" }`
    pub fn read(&mut self, group_id: &[u8], message: &[u8]) -> Result<js_sys::Object, JsError> {
        let out = js_sys::Object::new();
        let set = |key: &str, value: &JsValue| {
            js_sys::Reflect::set(&out, &JsValue::from_str(key), value).expect("plain object");
        };
        match self.0.read(group_id, message).map_err(js)? {
            crate::Incoming::Text { sender, text } => {
                set("kind", &JsValue::from_str("text"));
                set("sender", &js_sys::Uint8Array::from(&sender[..]));
                set("text", &js_sys::Uint8Array::from(&text[..]));
            }
            crate::Incoming::Changed => set("kind", &JsValue::from_str("changed")),
            crate::Incoming::Removed => set("kind", &JsValue::from_str("removed")),
        }
        Ok(out)
    }

    #[wasm_bindgen(js_name = callKey)]
    pub fn call_key(&self, group_id: &[u8]) -> Result<Vec<u8>, JsError> {
        self.0.call_key(group_id).map_err(js)
    }

    #[wasm_bindgen(js_name = safetyCode)]
    pub fn safety_code(&self, group_id: &[u8]) -> Result<Vec<u8>, JsError> {
        self.0.safety_code(group_id).map_err(js)
    }
}

#[wasm_bindgen(js_class = Device)]
impl WasmDevice {
    /// Close this device: its state is gone from memory
    pub fn close(self) {}
}

fn bundle(error: crate::bundle::BundleError) -> JsError {
    JsError::new(&error.to_string())
}

/// Holds the bundle key inside WebAssembly: JavaScript never sees it
#[wasm_bindgen]
pub struct Vault(crate::bundle::BundleKey);

#[wasm_bindgen]
impl Vault {
    /// A new bundle key (switching encryption on)
    pub fn generate() -> Vault {
        Vault(crate::bundle::BundleKey::generate())
    }

    #[wasm_bindgen(js_name = fromPasskey)]
    pub fn from_passkey(
        account: &str,
        credential_id: &[u8],
        prf: &[u8],
        wrapped: &[u8],
    ) -> Result<Vault, JsError> {
        crate::bundle::unwrap_with_passkey(account, credential_id, prf, wrapped)
            .map(Vault)
            .map_err(bundle)
    }

    #[wasm_bindgen(js_name = fromWords)]
    pub fn from_words(account: &str, words: &str, wrapped: &[u8]) -> Result<Vault, JsError> {
        crate::bundle::unwrap_with_recovery(account, words, wrapped)
            .map(Vault)
            .map_err(bundle)
    }

    #[wasm_bindgen(js_name = wrapForPasskey)]
    pub fn wrap_for_passkey(&self, account: &str, credential_id: &[u8], prf: &[u8]) -> Vec<u8> {
        crate::bundle::wrap_with_passkey(&self.0, account, credential_id, prf)
    }

    #[wasm_bindgen(js_name = wrapForWords)]
    pub fn wrap_for_words(&self, account: &str, words: &str) -> Result<Vec<u8>, JsError> {
        crate::bundle::wrap_with_recovery(&self.0, account, words).map_err(bundle)
    }

    /// Lock a device's state for the server
    #[wasm_bindgen(js_name = lockDevice)]
    pub fn lock_device(&self, account: &str, device_id: &str, device: &WasmDevice) -> Vec<u8> {
        crate::bundle::lock_state(&self.0, account, device_id, &device.0.export_state())
    }

    /// Open a device's state the server returned
    #[wasm_bindgen(js_name = openDevice)]
    pub fn open_device(
        &self,
        account: &str,
        device_id: &str,
        locked: &[u8],
    ) -> Result<WasmDevice, JsError> {
        let state =
            crate::bundle::unlock_state(&self.0, account, device_id, locked).map_err(bundle)?;
        crate::Device::restore(&state).map(WasmDevice).map_err(js)
    }

    /// Lock one message for the account's history archive
    #[wasm_bindgen(js_name = lockArchive)]
    pub fn lock_archive(&self, account: &str, message: &str, plain: &[u8]) -> Vec<u8> {
        crate::bundle::lock_archive(&self.0, account, message, plain)
    }

    /// Open one message of the history archive
    #[wasm_bindgen(js_name = openArchive)]
    pub fn open_archive(
        &self,
        account: &str,
        message: &str,
        locked: &[u8],
    ) -> Result<Vec<u8>, JsError> {
        crate::bundle::unlock_archive(&self.0, account, message, locked)
            .map(|plain| plain.to_vec())
            .map_err(bundle)
    }

    /// Lock: the bundle key is wiped from memory
    pub fn close(self) {}
}

#[wasm_bindgen(js_name = newRecoveryWords)]
pub fn new_recovery_words() -> String {
    crate::bundle::new_recovery_words().to_string()
}

#[wasm_bindgen(js_name = recoveryWordsValid)]
pub fn recovery_words_valid(words: &str) -> bool {
    crate::bundle::recovery_words_valid(words)
}
