//! AES-256-GCM для site_token (спека §6). Ключ только из ENV, в БД и бэкап
//! не попадает. Формат: nonce (12 байт) ‖ шифртекст.
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};

use crate::error::ApiError;

pub struct TokenCipher(Aes256Gcm);

const NONCE_LEN: usize = 12;

impl TokenCipher {
    pub fn new(key: [u8; 32]) -> Self {
        Self(Aes256Gcm::new(&key.into()))
    }

    pub fn encrypt(&self, plain: &[u8]) -> Result<Vec<u8>, ApiError> {
        let nonce: [u8; NONCE_LEN] = rand::random();
        let ct = self
            .0
            .encrypt(Nonce::from_slice(&nonce), plain)
            .map_err(|_| ApiError::internal("шифрование токена"))?;
        Ok([nonce.as_slice(), &ct].concat())
    }

    pub fn decrypt(&self, blob: &[u8]) -> Result<Vec<u8>, ApiError> {
        if blob.len() < NONCE_LEN {
            return Err(ApiError::internal("короткий шифртекст"));
        }
        let (nonce, ct) = blob.split_at(NONCE_LEN);
        self.0
            .decrypt(Nonce::from_slice(nonce), ct)
            .map_err(|_| ApiError::internal("расшифровка токена: неверный MANGADL_TOKEN_KEY?"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_unique_nonce_and_tamper_detection() {
        let c = TokenCipher::new([3; 32]);
        let a = c.encrypt(b"secret").unwrap();
        let b = c.encrypt(b"secret").unwrap();
        assert_ne!(a, b, "свой nonce на запись");
        assert_eq!(c.decrypt(&a).unwrap(), b"secret");
        let mut bad = a.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(c.decrypt(&bad).is_err());
        assert!(TokenCipher::new([4; 32]).decrypt(&a).is_err(), "чужой ключ");
    }
}
