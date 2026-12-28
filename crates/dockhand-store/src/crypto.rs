use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use dockhand_core::{DockhandError, Result};
use rand::RngCore;
use std::path::Path;
use zeroize::Zeroize;

/// AES-256-GCM cipher used to encrypt SSH private keys, passphrases, agent tokens, and TLS certs at rest.
#[derive(Clone)]
pub struct VaultCipher {
    key: [u8; 32],
}

impl Drop for VaultCipher {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl VaultCipher {
    pub fn from_bytes(key: [u8; 32]) -> Self {
        Self { key }
    }

    /// Loads the master key from `DOCKHAND_MASTER_KEY` (64 hex chars or base64 32 bytes),
    /// or from `key_path`, generating and saving a `0600` keyfile if absent.
    pub fn load_or_create(key_path: &Path) -> Result<Self> {
        if let Ok(env_val) = std::env::var("DOCKHAND_MASTER_KEY") {
            let trimmed = env_val.trim();
            if let Ok(decoded) = hex::decode(trimmed) {
                if decoded.len() == 32 {
                    let mut key = [0u8; 32];
                    key.copy_from_slice(&decoded);
                    return Ok(Self { key });
                }
            }
            if let Ok(decoded) = B64.decode(trimmed) {
                if decoded.len() == 32 {
                    let mut key = [0u8; 32];
                    key.copy_from_slice(&decoded);
                    return Ok(Self { key });
                }
            }
            return Err(DockhandError::Crypto(
                "DOCKHAND_MASTER_KEY must be 32 bytes (hex or base64)".into(),
            ));
        }

        if key_path.exists() {
            let bytes = std::fs::read(key_path)?;
            if bytes.len() == 32 {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                return Ok(Self { key });
            }
            let txt = String::from_utf8_lossy(&bytes).trim().to_string();
            if let Ok(decoded) = hex::decode(&txt) {
                if decoded.len() == 32 {
                    let mut key = [0u8; 32];
                    key.copy_from_slice(&decoded);
                    return Ok(Self { key });
                }
            }
            return Err(DockhandError::Crypto(format!(
                "invalid master key length at {}",
                key_path.display()
            )));
        }

        if let Some(parent) = key_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut key = [0u8; 32];
        rand::rng().fill_bytes(&mut key);
        std::fs::write(key_path, hex::encode(key))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o600);
            std::fs::set_permissions(key_path, perms)?;
        }
        Ok(Self { key })
    }

    pub fn encrypt(&self, plaintext: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|e| DockhandError::Crypto(e.to_string()))?;
        let mut nonce_bytes = [0u8; 12];
        rand::rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ct = cipher
            .encrypt(nonce, plaintext)
            .map_err(|e| DockhandError::Crypto(e.to_string()))?;
        Ok((ct, nonce_bytes.to_vec()))
    }

    pub fn decrypt(&self, ciphertext: &[u8], nonce_bytes: &[u8]) -> Result<Vec<u8>> {
        if nonce_bytes.len() != 12 {
            return Err(DockhandError::Crypto("invalid nonce length".into()));
        }
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|e| DockhandError::Crypto(e.to_string()))?;
        let nonce = Nonce::from_slice(nonce_bytes);
        cipher
            .decrypt(nonce, ciphertext)
            .map_err(|e| DockhandError::Crypto(format!("decrypt failed: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aead_roundtrip_and_tamper_detection() {
        let cipher = VaultCipher::from_bytes([7u8; 32]);
        let secret = b"-----BEGIN OPENSSH PRIVATE KEY-----secret";
        let (mut ct, nonce) = cipher.encrypt(secret).unwrap();
        let dec = cipher.decrypt(&ct, &nonce).unwrap();
        assert_eq!(dec, secret);

        // Tamper one byte -> decrypt must fail.
        ct[0] ^= 0xff;
        assert!(cipher.decrypt(&ct, &nonce).is_err());
    }
}
