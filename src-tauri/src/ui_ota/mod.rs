mod archive;

pub use archive::{extract_verified_zip, ArchiveLimits};

use reqwest::Url;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum UiOtaError {
    #[error("invalid UI manifest: {0}")]
    Manifest(#[from] serde_json::Error),
    #[error("invalid UI version: {0}")]
    Version(#[from] semver::Error),
    #[error("UI update URL must be HTTPS")]
    InvalidUrl,
    #[error("UI update SHA-256 must encode exactly 32 bytes")]
    InvalidSha256,
    #[error("UI update SHA-256 does not match the archive")]
    HashMismatch,
    #[error("invalid ZIP entry path")]
    InvalidPath,
    #[error("duplicate or conflicting ZIP entry path")]
    ConflictingPath,
    #[error("unsupported ZIP entry type")]
    UnsupportedEntry,
    #[error("UI archive exceeds extraction limits")]
    ArchiveLimit,
    #[error("UI archive must contain a root index.html file")]
    MissingIndex,
    #[error("UI archive destination already exists")]
    DestinationExists,
    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiManifest {
    pub version: Version,
    pub url: Url,
    pub sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    version: String,
    url: String,
    sha256: String,
}

fn decode_sha256(expected: &str) -> Result<[u8; 32], UiOtaError> {
    let bytes = hex::decode(expected).map_err(|_| UiOtaError::InvalidSha256)?;
    bytes.try_into().map_err(|_| UiOtaError::InvalidSha256)
}

pub fn parse_ui_manifest(bytes: &[u8]) -> Result<UiManifest, UiOtaError> {
    let raw: RawManifest = serde_json::from_slice(bytes)?;
    let version = Version::parse(&raw.version)?;
    let url = Url::parse(&raw.url).map_err(|_| UiOtaError::InvalidUrl)?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(UiOtaError::InvalidUrl);
    }
    let sha256 = hex::encode(decode_sha256(&raw.sha256)?);
    Ok(UiManifest {
        version,
        url,
        sha256,
    })
}

pub fn is_newer_ui_version(candidate: &str, current: &str) -> Result<bool, UiOtaError> {
    Ok(Version::parse(candidate)? > Version::parse(current)?)
}

pub fn verify_sha256(bytes: &[u8], expected: &str) -> Result<String, UiOtaError> {
    let expected = decode_sha256(expected)?;
    let actual = Sha256::digest(bytes);
    if actual[..] != expected[..] {
        return Err(UiOtaError::HashMismatch);
    }
    Ok(hex::encode(actual))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    #[test]
    fn validates_manifest_fields() {
        let valid = format!(
            r#"{{"version":"0.4.0","url":"https://example.com/ui.zip","sha256":"{GOOD_HASH}"}}"#
        );
        let manifest = parse_ui_manifest(valid.as_bytes()).unwrap();
        assert_eq!(manifest.version.to_string(), "0.4.0");
        assert_eq!(manifest.url.as_str(), "https://example.com/ui.zip");
        assert_eq!(manifest.sha256, GOOD_HASH);

        assert!(
            parse_ui_manifest(br#"{"version":"next","url":"https://x","sha256":"00"}"#).is_err()
        );
        assert!(parse_ui_manifest(
            format!(r#"{{"version":"0.4.0","url":"http://x/ui.zip","sha256":"{GOOD_HASH}"}}"#)
                .as_bytes()
        )
        .is_err());
        assert!(
            parse_ui_manifest(
                format!(
                    r#"{{"version":"0.4.0","url":"https://x/ui.zip","sha256":"{GOOD_HASH}","extra":true}}"#
                )
                .as_bytes()
            )
            .is_err()
        );
        assert!(parse_ui_manifest(
            br#"{"version":"0.4.0","url":"https://x/ui.zip","sha256":"00"}"#
        )
        .is_err());
    }

    #[test]
    fn compares_semver_and_checks_digest() {
        assert!(is_newer_ui_version("0.4.0", "0.3.1").unwrap());
        assert!(!is_newer_ui_version("0.3.1-rc.1", "0.3.1").unwrap());
        assert!(is_newer_ui_version("next", "0.3.1").is_err());
        assert!(verify_sha256(b"ui", "wrong").is_err());
        assert_eq!(
            verify_sha256(
                b"ui",
                "d3ef7de562f9a4a34a9a0b05a112955fdecdd0102c3faae5eeb03a195091a5e4"
            )
            .unwrap(),
            "d3ef7de562f9a4a34a9a0b05a112955fdecdd0102c3faae5eeb03a195091a5e4"
        );
    }
}
