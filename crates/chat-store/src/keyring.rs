//! Application key management: versioned data-encryption keys and the HMAC key used to
//! derive the email blind index.
//!
//! Keys are sourced from the environment only (`APP_DATA_KEY_V<n>` and `APP_HMAC_KEY`),
//! never logged, and zeroized on drop. [`Keyring`]'s `Debug` impl redacts key material.

use std::collections::BTreeMap;
use std::fmt;

use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

type HmacSha256 = Hmac<Sha256>;

/// Errors that can occur while loading or using a [`Keyring`].
#[derive(Debug, thiserror::Error)]
pub enum KeyringError {
    #[error("missing required key: {0}")]
    Missing(&'static str),
    #[error("invalid key {name}: {reason}")]
    Invalid { name: String, reason: String },
    #[error("unknown key version: {0}")]
    UnknownKeyVersion(i16),
}

/// A versioned set of application data-encryption keys plus the HMAC key used for blind
/// indexing. All key material is wrapped in [`Zeroizing`] and never exposed via `Debug`.
#[derive(Clone)]
pub struct Keyring {
    hmac_key: Zeroizing<[u8; 32]>,
    data_keys: BTreeMap<i16, Zeroizing<[u8; 32]>>,
}

impl fmt::Debug for Keyring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keyring")
            .field("hmac_key", &"<redacted>")
            .field(
                "data_key_versions",
                &self.data_keys.keys().copied().collect::<Vec<_>>(),
            )
            .finish()
    }
}

/// Upper bound (inclusive) for probing `APP_DATA_KEY_V<n>` past the first gap, so a
/// higher version set behind a missing lower one is reported as an error rather than
/// silently ignored (see `from_lookup`).
const MAX_PROBED_VERSION: i16 = 32;

impl Keyring {
    /// Builds a `Keyring` from an arbitrary key-value lookup function, probing
    /// `APP_DATA_KEY_V1`, `APP_DATA_KEY_V2`, ... until the first missing version.
    /// `APP_HMAC_KEY` and `APP_DATA_KEY_V1` are required. A later version set past a gap
    /// (e.g. `V1` and `V3` but not `V2`) is a configuration error, not silently ignored.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Keyring, KeyringError> {
        let hmac_raw = lookup("APP_HMAC_KEY").ok_or(KeyringError::Missing("APP_HMAC_KEY"))?;
        let hmac_key = decode_key("APP_HMAC_KEY", &hmac_raw)?;

        let mut data_keys = BTreeMap::new();
        let mut version: i16 = 1;
        while let Some(raw) = lookup(&format!("APP_DATA_KEY_V{version}")) {
            let name = format!("APP_DATA_KEY_V{version}");
            let key = decode_key(&name, &raw)?;
            data_keys.insert(version, key);
            version += 1;
        }

        if !data_keys.contains_key(&1) {
            return Err(KeyringError::Missing("APP_DATA_KEY_V1"));
        }

        // `version` is the first missing version found by the contiguous scan above.
        // Keep probing past it: if any higher version is actually set, the gap is a
        // configuration error rather than a silently truncated version list.
        for probe in version..=MAX_PROBED_VERSION {
            if lookup(&format!("APP_DATA_KEY_V{probe}")).is_some() {
                return Err(KeyringError::Invalid {
                    name: format!("APP_DATA_KEY_V{version}"),
                    reason: format!("gap in key versions (APP_DATA_KEY_V{version} is not set)"),
                });
            }
        }

        Ok(Keyring {
            hmac_key,
            data_keys,
        })
    }

    /// Builds a `Keyring` by reading the required keys from the process environment.
    pub fn from_env() -> Result<Keyring, KeyringError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Returns the highest data key version present in this keyring.
    ///
    /// `from_lookup`/`from_env` guarantee `V1` is present, so `data_keys` is never empty.
    pub fn current_version(&self) -> i16 {
        *self
            .data_keys
            .keys()
            .next_back()
            .expect("Keyring always has at least APP_DATA_KEY_V1")
    }

    /// Returns the data key for the given version, or `UnknownKeyVersion` if absent.
    pub fn data_key(&self, version: i16) -> Result<&[u8; 32], KeyringError> {
        self.data_keys
            .get(&version)
            .map(|key| &**key)
            .ok_or(KeyringError::UnknownKeyVersion(version))
    }

    /// Computes the email blind index: `HMAC_SHA256(APP_HMAC_KEY, email.trim().to_lowercase())`.
    pub fn email_blind_index(&self, email: &str) -> [u8; 32] {
        let normalized = email.trim().to_lowercase();
        let mut mac =
            HmacSha256::new_from_slice(&*self.hmac_key).expect("HMAC accepts any key length");
        mac.update(normalized.as_bytes());
        mac.finalize().into_bytes().into()
    }
}

/// Decodes a 32-byte key from hex (if the input is 64 hex characters) or Base64 otherwise.
pub(crate) fn decode_key(name: &str, raw: &str) -> Result<Zeroizing<[u8; 32]>, KeyringError> {
    let bytes = if raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        hex::decode(raw).map_err(|err| KeyringError::Invalid {
            name: name.to_string(),
            reason: format!("invalid hex: {err}"),
        })?
    } else {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD
            .decode(raw)
            .map_err(|err| KeyringError::Invalid {
                name: name.to_string(),
                reason: format!("invalid base64: {err}"),
            })?
    };

    let array: [u8; 32] = bytes
        .try_into()
        .map_err(|bytes: Vec<u8>| KeyringError::Invalid {
            name: name.to_string(),
            reason: format!("expected 32 bytes, got {}", bytes.len()),
        })?;

    Ok(Zeroizing::new(array))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use std::collections::HashMap;

    fn lookup_from(map: HashMap<&'static str, String>) -> impl Fn(&str) -> Option<String> {
        move |name: &str| map.get(name).cloned()
    }

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn accepts_base64_and_hex_32_byte_keys() {
        let hmac_bytes = [7u8; 32];
        let data_v1_bytes = [9u8; 32];

        let mut map = HashMap::new();
        map.insert("APP_HMAC_KEY", hex::encode(hmac_bytes));
        map.insert("APP_DATA_KEY_V1", b64(&data_v1_bytes));

        let keyring = Keyring::from_lookup(lookup_from(map)).expect("keyring should load");

        assert_eq!(keyring.data_key(1).unwrap(), &data_v1_bytes);
        // Exercise the HMAC key indirectly via blind index (no public accessor for raw bytes).
        let _ = keyring.email_blind_index("someone@example.com");
    }

    #[test]
    fn rejects_wrong_length_key() {
        let mut map = HashMap::new();
        map.insert("APP_HMAC_KEY", hex::encode([1u8; 32]));
        map.insert("APP_DATA_KEY_V1", b64(&[2u8; 31]));

        let err = Keyring::from_lookup(lookup_from(map)).unwrap_err();
        match err {
            KeyringError::Invalid { name, .. } => assert_eq!(name, "APP_DATA_KEY_V1"),
            other => panic!("expected Invalid, got {other:?}"),
        }
    }

    #[test]
    fn missing_hmac_key_errors() {
        let mut map = HashMap::new();
        map.insert("APP_DATA_KEY_V1", b64(&[2u8; 32]));

        let err = Keyring::from_lookup(lookup_from(map)).unwrap_err();
        match err {
            KeyringError::Missing(name) => assert_eq!(name, "APP_HMAC_KEY"),
            other => panic!("expected Missing, got {other:?}"),
        }
    }

    #[test]
    fn missing_data_key_v1_errors() {
        let mut map = HashMap::new();
        map.insert("APP_HMAC_KEY", hex::encode([1u8; 32]));

        let err = Keyring::from_lookup(lookup_from(map)).unwrap_err();
        match err {
            KeyringError::Missing(name) => assert_eq!(name, "APP_DATA_KEY_V1"),
            other => panic!("expected Missing, got {other:?}"),
        }
    }

    #[test]
    fn current_version_is_highest() {
        let mut map = HashMap::new();
        map.insert("APP_HMAC_KEY", hex::encode([1u8; 32]));
        map.insert("APP_DATA_KEY_V1", b64(&[1u8; 32]));
        map.insert("APP_DATA_KEY_V2", b64(&[2u8; 32]));

        let keyring = Keyring::from_lookup(lookup_from(map)).expect("keyring should load");

        assert_eq!(keyring.current_version(), 2);
    }

    #[test]
    fn unknown_version_is_typed_error() {
        let mut map = HashMap::new();
        map.insert("APP_HMAC_KEY", hex::encode([1u8; 32]));
        map.insert("APP_DATA_KEY_V1", b64(&[1u8; 32]));

        let keyring = Keyring::from_lookup(lookup_from(map)).expect("keyring should load");

        match keyring.data_key(5) {
            Err(KeyringError::UnknownKeyVersion(5)) => {}
            other => panic!("expected UnknownKeyVersion(5), got {other:?}"),
        }
    }

    #[test]
    fn gap_in_versions_is_an_error() {
        let mut map = HashMap::new();
        map.insert("APP_HMAC_KEY", hex::encode([1u8; 32]));
        map.insert("APP_DATA_KEY_V1", b64(&[1u8; 32]));
        map.insert("APP_DATA_KEY_V3", b64(&[3u8; 32]));

        let err = Keyring::from_lookup(lookup_from(map)).unwrap_err();

        match err {
            KeyringError::Invalid { name, reason } => {
                assert_eq!(name, "APP_DATA_KEY_V2");
                assert!(reason.contains("APP_DATA_KEY_V2"));
            }
            other => panic!("expected Invalid, got {other:?}"),
        }
    }

    #[test]
    fn blind_index_ignores_case_and_whitespace() {
        let mut map = HashMap::new();
        map.insert("APP_HMAC_KEY", hex::encode([3u8; 32]));
        map.insert("APP_DATA_KEY_V1", b64(&[1u8; 32]));

        let keyring = Keyring::from_lookup(lookup_from(map)).expect("keyring should load");

        let a = keyring.email_blind_index("  Foo@Bar.com ");
        let b = keyring.email_blind_index("foo@bar.com");
        let c = keyring.email_blind_index("foo@baz.com");

        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn debug_does_not_leak_key_bytes() {
        let hmac_bytes = [42u8; 32];
        let data_bytes = [43u8; 32];

        let mut map = HashMap::new();
        map.insert("APP_HMAC_KEY", hex::encode(hmac_bytes));
        map.insert("APP_DATA_KEY_V1", b64(&data_bytes));
        map.insert("APP_DATA_KEY_V2", b64(&[44u8; 32]));

        let keyring = Keyring::from_lookup(lookup_from(map)).expect("keyring should load");

        let debug_output = format!("{keyring:?}");

        assert!(debug_output.contains("<redacted>"));
        assert!(debug_output.contains("data_key_versions: [1, 2]"));
        assert!(!debug_output.contains(&hex::encode(hmac_bytes)));
        assert!(!debug_output.contains(&b64(&data_bytes)));
    }
}
