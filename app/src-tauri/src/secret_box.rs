//! Keeps the user's own API key encrypted at rest ("enc:<base64>" in settings.json), like Electron's safeStorage.
//!
//! Windows: the same format Electron (Chromium OSCrypt) uses: "v10" + 12-byte nonce + AES-256-GCM, with the key in
//! <userData>/Local State (os_crypt.encrypted_key, protected by DPAPI). A key saved by the Electron app opens here
//! and the other way round. macOS / Linux: "k10" + nonce + AES-256-GCM with a key kept in the OS keychain; a key
//! the Electron app saved there can't be opened and is entered again (the form says so).

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use rand::RngCore;
use std::path::PathBuf;
use std::sync::OnceLock;

static USER_DATA: OnceLock<PathBuf> = OnceLock::new();

pub fn init(user_data: PathBuf) {
    let _ = USER_DATA.set(user_data);
}

fn reenter() -> String {
    crate::i18n::t("The saved API key cannot be opened on this computer. Re-enter it in Use your own API key.")
}

fn unavailable() -> String {
    crate::i18n::t("Secure key storage is unavailable. Enable your operating system's keychain before saving or using an API key. Key-free local models still work.")
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

fn encrypt_with(key: &[u8], prefix: &[u8], plain: &str) -> Result<String, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| e.to_string())?;
    let mut nonce = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce);
    let ct = cipher.encrypt(Nonce::from_slice(&nonce), plain.as_bytes()).map_err(|_| unavailable())?;
    let mut blob = prefix.to_vec();
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ct);
    Ok(format!("enc:{}", b64().encode(blob)))
}

fn decrypt_with(key: &[u8], body: &[u8]) -> Result<String, String> {
    if body.len() < 12 + 16 {
        return Err(reenter());
    }
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| reenter())?;
    let plain = cipher.decrypt(Nonce::from_slice(&body[..12]), &body[12..]).map_err(|_| reenter())?;
    String::from_utf8(plain).map_err(|_| reenter())
}

/// Seals a key for settings.json.
pub fn seal(plain: &str) -> Result<String, String> {
    let key = platform::master_key(true)?.ok_or_else(unavailable)?;
    encrypt_with(&key, platform::PREFIX, plain)
}

/// Opens a sealed key. Older builds saved plain values: those come back as they are.
pub fn open(stored: &str) -> Result<String, String> {
    let Some(encoded) = stored.strip_prefix("enc:") else { return Ok(stored.to_string()) };
    let blob = b64().decode(encoded).map_err(|_| reenter())?;
    if blob.len() < 3 || &blob[..3] != platform::PREFIX {
        return Err(reenter());
    }
    let key = platform::master_key(false)?.ok_or_else(reenter)?;
    decrypt_with(&key, &blob[3..])
}

/// A key saved in plain text by an old build is sealed on startup (the setting stays if the keychain is missing).
pub fn seal_legacy(settings: &crate::settings::SettingsStore) {
    let Some(own) = settings.get().own_key else { return };
    if own.key.is_empty() || own.key.starts_with("enc:") {
        return;
    }
    match seal(&own.key) {
        Ok(key) => {
            settings.update(&serde_json::json!({ "ownKey": { "baseUrl": own.base_url, "model": own.model, "key": key } }), crate::settings::Origin::Local);
        }
        Err(_) => crate::warn!("settings", "The existing API key needs an available OS keychain; the saved setting was retained."),
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use serde_json::{json, Value};
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};

    pub const PREFIX: &[u8] = b"v10";

    fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
        unsafe {
            let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
            let mut out = CRYPT_INTEGER_BLOB::default();
            let ok = if protect {
                CryptProtectData(&input, None, None, None, None, 0, &mut out)
            } else {
                CryptUnprotectData(&input, None, None, None, None, 0, &mut out)
            };
            ok.ok()?;
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            let _ = LocalFree(Some(HLOCAL(out.pbData as *mut core::ffi::c_void)));
            Some(bytes)
        }
    }

    /// The OSCrypt key from <userData>/Local State; created (as Chromium would) when `create` and missing.
    pub fn master_key(create: bool) -> Result<Option<Vec<u8>>, String> {
        let Some(dir) = USER_DATA.get() else { return Err(super::unavailable()) };
        let file = dir.join("Local State");
        let mut state: Value = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({}));
        if let Some(enc) = state["os_crypt"]["encrypted_key"].as_str() {
            let raw = b64().decode(enc).map_err(|_| super::reenter())?;
            let blob = raw.strip_prefix(b"DPAPI").ok_or_else(super::reenter)?;
            return Ok(dpapi(blob, false));
        }
        if !create {
            return Ok(None);
        }
        let mut key = vec![0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        let protected = dpapi(&key, true).ok_or_else(super::unavailable)?;
        let mut stored = b"DPAPI".to_vec();
        stored.extend_from_slice(&protected);
        if !state.is_object() {
            state = json!({});
        }
        state["os_crypt"]["encrypted_key"] = json!(b64().encode(stored));
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        std::fs::write(&file, serde_json::to_string(&state).unwrap_or_default()).map_err(|e| e.to_string())?;
        Ok(Some(key))
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    pub const PREFIX: &[u8] = b"k10";
    const SERVICE: &str = "Meetingly Key Storage";
    const ACCOUNT: &str = "Meetingly";

    pub fn master_key(create: bool) -> Result<Option<Vec<u8>>, String> {
        let entry = keyring::Entry::new(SERVICE, ACCOUNT).map_err(|_| super::unavailable())?;
        match entry.get_password() {
            Ok(p) => Ok(b64().decode(p).ok()),
            Err(keyring::Error::NoEntry) if create => {
                let mut key = vec![0u8; 32];
                rand::thread_rng().fill_bytes(&mut key);
                entry.set_password(&b64().encode(&key)).map_err(|_| super::unavailable())?;
                Ok(Some(key))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(super::unavailable()),
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn seals_and_opens_with_the_chromium_key_and_reads_plain_legacy_values() {
        let dir = std::env::temp_dir().join(format!("meetingly-box-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        init(dir.clone());
        let sealed = seal("sk-test-123").unwrap();
        assert!(sealed.starts_with("enc:"));
        assert_eq!(open(&sealed).unwrap(), "sk-test-123");
        assert_eq!(open("plain-old").unwrap(), "plain-old");
        assert!(open("enc:AAAA").is_err());
        let state: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("Local State")).unwrap()).unwrap();
        assert!(state["os_crypt"]["encrypted_key"].as_str().is_some());
        let _ = std::fs::remove_dir_all(dir);
    }
}
