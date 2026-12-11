use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use app_core::{app_data_root, AppError, AppResult};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

const SERVICE_NAME: &str = "com.aetherdesk.vault";

pub struct CredentialVault {
    fallback_path: PathBuf,
    lock: Mutex<()>,
}

impl CredentialVault {
    pub fn new() -> Self {
        let dir = app_data_root().join("vault");
        let _ = std::fs::create_dir_all(&dir);
        Self {
            fallback_path: dir.join("secrets.enc"),
            lock: Mutex::new(()),
        }
    }

    pub fn set_secret(&self, key: &str, value: &str) -> AppResult<()> {
        if let Ok(entry) = keyring::Entry::new(SERVICE_NAME, key) {
            if entry.set_password(value).is_ok() {
                return Ok(());
            }
        }
        self.set_fallback_secret(key, value)
    }

    pub fn get_secret(&self, key: &str) -> AppResult<Option<String>> {
        if let Ok(entry) = keyring::Entry::new(SERVICE_NAME, key) {
            match entry.get_password() {
                Ok(v) => return Ok(Some(v)),
                Err(keyring::Error::NoEntry) => {}
                Err(_) => {}
            }
        }
        self.get_fallback_secret(key)
    }

    pub fn delete_secret(&self, key: &str) -> AppResult<()> {
        if let Ok(entry) = keyring::Entry::new(SERVICE_NAME, key) {
            let _ = entry.delete_credential();
        }
        self.delete_fallback_secret(key)
    }

    fn derive_local_key(&self) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(SERVICE_NAME.as_bytes());
        hasher.update(
            std::env::var("USERNAME")
                .or_else(|_| std::env::var("USER"))
                .unwrap_or_else(|_| "aether-local-user".into())
                .as_bytes(),
        );
        hasher.update(self.fallback_path.to_string_lossy().as_bytes());
        let digest = hasher.finalize();
        let mut key = [0u8; 32];
        key.copy_from_slice(&digest[..32]);
        key
    }

    fn load_map(&self) -> AppResult<HashMap<String, String>> {
        if !self.fallback_path.exists() {
            return Ok(HashMap::new());
        }
        let raw = std::fs::read_to_string(&self.fallback_path)?;
        let decoded = B64
            .decode(raw.trim())
            .map_err(|e| AppError::Vault(e.to_string()))?;
        if decoded.len() < 13 {
            return Ok(HashMap::new());
        }
        let (nonce_bytes, ciphertext) = decoded.split_at(12);
        let key = self.derive_local_key();
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| AppError::Vault(e.to_string()))?;
        let plaintext = cipher
            .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
            .map_err(|e| AppError::Vault(e.to_string()))?;
        let map: HashMap<String, String> =
            serde_json::from_slice(&plaintext).map_err(|e| AppError::Vault(e.to_string()))?;
        Ok(map)
    }

    fn save_map(&self, map: &HashMap<String, String>) -> AppResult<()> {
        let plaintext = serde_json::to_vec(map).map_err(|e| AppError::Vault(e.to_string()))?;
        let key = self.derive_local_key();
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| AppError::Vault(e.to_string()))?;
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_ref())
            .map_err(|e| AppError::Vault(e.to_string()))?;
        let mut combined = Vec::with_capacity(12 + ciphertext.len());
        combined.extend_from_slice(&nonce_bytes);
        combined.extend_from_slice(&ciphertext);
        std::fs::write(&self.fallback_path, B64.encode(combined))?;
        Ok(())
    }

    fn set_fallback_secret(&self, key: &str, value: &str) -> AppResult<()> {
        let _g = self.lock.lock().map_err(|e| AppError::Vault(e.to_string()))?;
        let mut map = self.load_map().unwrap_or_default();
        map.insert(key.to_string(), value.to_string());
        self.save_map(&map)
    }

    fn get_fallback_secret(&self, key: &str) -> AppResult<Option<String>> {
        let _g = self.lock.lock().map_err(|e| AppError::Vault(e.to_string()))?;
        let map = self.load_map().unwrap_or_default();
        Ok(map.get(key).cloned())
    }

    fn delete_fallback_secret(&self, key: &str) -> AppResult<()> {
        let _g = self.lock.lock().map_err(|e| AppError::Vault(e.to_string()))?;
        let mut map = self.load_map().unwrap_or_default();
        map.remove(key);
        self.save_map(&map)
    }
}

impl Default for CredentialVault {
    fn default() -> Self {
        Self::new()
    }
}
