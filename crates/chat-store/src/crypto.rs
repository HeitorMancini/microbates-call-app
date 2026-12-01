//! Application-level AEAD sealing/opening for chat data at rest.
//!
//! Uses XChaCha20-Poly1305 with a fresh 24-byte CSPRNG nonce per seal and an
//! authenticated-but-not-encrypted associated data (AAD) value that binds ciphertext to
//! its context (e.g. the owning user, channel, or message). Errors never carry plaintext
//! or key material.

use crate::keyring::Keyring;
use uuid::Uuid;

/// A sealed (encrypted + authenticated) value, ready to persist.
#[derive(Debug, Clone)]
pub struct Sealed {
    pub ciphertext: Vec<u8>,
    pub nonce: [u8; 24],
    pub key_version: i16,
}

/// Errors that can occur while opening a sealed value. Never includes plaintext or key
/// material.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CryptoError {
    #[error("unknown key version: {0}")]
    UnknownKeyVersion(i16),
    #[error("bad nonce")]
    BadNonce,
    #[error("decryption failed")]
    Decrypt,
}

/// Seals `plaintext` under the keyring's current data key, authenticating `aad` alongside
/// it. A fresh random 24-byte nonce is generated for every call.
pub fn seal(keyring: &Keyring, plaintext: &[u8], aad: &[u8]) -> Sealed {
    seal_with_version(keyring, keyring.current_version(), plaintext, aad)
        .expect("current_version always refers to a present key")
}

/// Seals `plaintext` under a specific data key version (rather than always the keyring's
/// current one), authenticating `aad` alongside it. A fresh random 24-byte nonce is
/// generated for every call. Used when a row already has a `key_version` committed (e.g.
/// one column shared by multiple encrypted fields) and a newly-sealed field must stay
/// under that same version rather than silently moving to the keyring's current version.
pub fn seal_with_version(
    keyring: &Keyring,
    key_version: i16,
    plaintext: &[u8],
    aad: &[u8],
) -> Result<Sealed, CryptoError> {
    use chacha20poly1305::{aead::Aead, AeadCore, KeyInit, XChaCha20Poly1305, XNonce};
    use rand::rngs::OsRng;

    let key = keyring
        .data_key(key_version)
        .map_err(|_| CryptoError::UnknownKeyVersion(key_version))?;

    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce: XNonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);

    let ciphertext = cipher
        .encrypt(
            &nonce,
            chacha20poly1305::aead::Payload {
                msg: plaintext,
                aad,
            },
        )
        .expect("encryption with a valid key/nonce cannot fail");

    Ok(Sealed {
        ciphertext,
        nonce: nonce.into(),
        key_version,
    })
}

/// Opens a value previously produced by [`seal`]. `nonce` must be exactly 24 bytes and
/// `aad` must match the value passed to `seal` exactly, or this returns an error.
pub fn open(
    keyring: &Keyring,
    key_version: i16,
    nonce: &[u8],
    ciphertext: &[u8],
    aad: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    use chacha20poly1305::{aead::Aead, KeyInit, XChaCha20Poly1305, XNonce};

    let key = keyring
        .data_key(key_version)
        .map_err(|_| CryptoError::UnknownKeyVersion(key_version))?;

    let nonce: [u8; 24] = nonce.try_into().map_err(|_| CryptoError::BadNonce)?;
    let nonce = XNonce::from(nonce);

    let cipher = XChaCha20Poly1305::new(key.into());

    cipher
        .decrypt(
            &nonce,
            chacha20poly1305::aead::Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| CryptoError::Decrypt)
}

/// AAD for a user's encrypted email: the raw 16-byte user id.
pub fn aad_email(user_id: Uuid) -> Vec<u8> {
    user_id.as_bytes().to_vec()
}

pub fn aad_pending_registration_email(id: Uuid) -> Vec<u8> {
    let mut out = b"pending-registration-email:v1".to_vec();
    out.extend_from_slice(id.as_bytes());
    out
}

/// AAD for a user's MFA secret: user id || `b"mfa"`.
pub fn aad_mfa(user_id: Uuid) -> Vec<u8> {
    let mut out = user_id.as_bytes().to_vec();
    out.extend_from_slice(b"mfa");
    out
}

/// AAD for message content: channel id || message id (16 raw bytes each).
pub fn aad_message(channel_id: Uuid, message_id: Uuid) -> Vec<u8> {
    let mut out = channel_id.as_bytes().to_vec();
    out.extend_from_slice(message_id.as_bytes());
    out
}

/// AAD for attachments: channel id || message id || `b"attachments"`.
pub fn aad_attachments(channel_id: Uuid, message_id: Uuid) -> Vec<u8> {
    let mut out = channel_id.as_bytes().to_vec();
    out.extend_from_slice(message_id.as_bytes());
    out.extend_from_slice(b"attachments");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use std::collections::HashMap;

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    /// Keyring with only `APP_DATA_KEY_V1` set (current_version() == 1).
    fn keyring_v1() -> Keyring {
        let mut map = HashMap::new();
        map.insert("APP_HMAC_KEY", hex::encode([1u8; 32]));
        map.insert("APP_DATA_KEY_V1", b64(&[11u8; 32]));
        Keyring::from_lookup(move |name| map.get(name).cloned()).expect("keyring should load")
    }

    /// Keyring with `APP_DATA_KEY_V1` and `APP_DATA_KEY_V2` set (current_version() == 2),
    /// where V1 matches `keyring_v1()`'s key so values sealed by one can be opened by the
    /// other after "rotation".
    fn keyring_v1_v2() -> Keyring {
        let mut map = HashMap::new();
        map.insert("APP_HMAC_KEY", hex::encode([1u8; 32]));
        map.insert("APP_DATA_KEY_V1", b64(&[11u8; 32]));
        map.insert("APP_DATA_KEY_V2", b64(&[22u8; 32]));
        Keyring::from_lookup(move |name| map.get(name).cloned()).expect("keyring should load")
    }

    #[test]
    fn roundtrip() {
        let keyring = keyring_v1();
        let plaintext = b"hello, sheeshcord";
        let aad = aad_email(Uuid::nil());

        let sealed = seal(&keyring, plaintext, &aad);
        let opened = open(
            &keyring,
            sealed.key_version,
            &sealed.nonce,
            &sealed.ciphertext,
            &aad,
        )
        .expect("roundtrip should succeed");

        assert_eq!(opened, plaintext);
    }

    #[test]
    fn nonce_differs_each_seal() {
        let keyring = keyring_v1();
        let plaintext = b"same plaintext";
        let aad = aad_email(Uuid::nil());

        let a = seal(&keyring, plaintext, &aad);
        let b = seal(&keyring, plaintext, &aad);

        assert_ne!(a.nonce, b.nonce);
        assert_ne!(a.ciphertext, b.ciphertext);
    }

    #[test]
    fn ciphertext_is_plaintext_len_plus_16() {
        let keyring = keyring_v1();
        let plaintext = b"0123456789";
        let aad = aad_email(Uuid::nil());

        let sealed = seal(&keyring, plaintext, &aad);

        assert_eq!(sealed.ciphertext.len(), plaintext.len() + 16);
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let keyring = keyring_v1();
        let aad = aad_email(Uuid::nil());
        let mut sealed = seal(&keyring, b"secret message", &aad);
        sealed.ciphertext[0] ^= 0xFF;

        let err = open(
            &keyring,
            sealed.key_version,
            &sealed.nonce,
            &sealed.ciphertext,
            &aad,
        )
        .unwrap_err();

        assert_eq!(err, CryptoError::Decrypt);
    }

    #[test]
    fn wrong_aad_fails() {
        let keyring = keyring_v1();
        let channel_a = Uuid::from_u128(1);
        let channel_b = Uuid::from_u128(2);
        let message_id = Uuid::from_u128(100);

        let sealed = seal(
            &keyring,
            b"message body",
            &aad_message(channel_a, message_id),
        );

        let err = open(
            &keyring,
            sealed.key_version,
            &sealed.nonce,
            &sealed.ciphertext,
            &aad_message(channel_b, message_id),
        )
        .unwrap_err();

        assert_eq!(err, CryptoError::Decrypt);
    }

    #[test]
    fn unknown_key_version_is_error() {
        let keyring = keyring_v1();
        let aad = aad_email(Uuid::nil());
        let sealed = seal(&keyring, b"data", &aad);

        let err = open(&keyring, 99, &sealed.nonce, &sealed.ciphertext, &aad).unwrap_err();

        assert_eq!(err, CryptoError::UnknownKeyVersion(99));
    }

    #[test]
    fn short_nonce_is_bad_nonce() {
        let keyring = keyring_v1();
        let aad = aad_email(Uuid::nil());
        let sealed = seal(&keyring, b"data", &aad);

        let short_nonce = &sealed.nonce[..12];
        let err = open(
            &keyring,
            sealed.key_version,
            short_nonce,
            &sealed.ciphertext,
            &aad,
        )
        .unwrap_err();

        assert_eq!(err, CryptoError::BadNonce);
    }

    #[test]
    fn mfa_and_email_aad_differ() {
        let user_id = Uuid::from_u128(42);

        assert_ne!(aad_email(user_id), aad_mfa(user_id));
    }

    #[test]
    fn open_with_old_version_after_rotation() {
        let keyring_before = keyring_v1();
        let aad = aad_email(Uuid::nil());

        // Sealed while only V1 existed.
        let sealed_old = seal(&keyring_before, b"pre-rotation secret", &aad);
        assert_eq!(sealed_old.key_version, 1);

        // After "rotation" the keyring has V1 (same key) and V2 (new current).
        let keyring_after = keyring_v1_v2();
        assert_eq!(keyring_after.current_version(), 2);

        let opened = open(
            &keyring_after,
            sealed_old.key_version,
            &sealed_old.nonce,
            &sealed_old.ciphertext,
            &aad,
        )
        .expect("old version should still open");
        assert_eq!(opened, b"pre-rotation secret");

        // New seals use V2.
        let sealed_new = seal(&keyring_after, b"post-rotation secret", &aad);
        assert_eq!(sealed_new.key_version, 2);
    }
}
