mod archive;

pub use archive::{extract_verified_zip, ArchiveLimits};

use reqwest::Url;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager};

const UI_MANIFEST_URL: &str = "https://chat.microbates.com/ui-manifest.json";
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const HASH_PREFIX_BYTES: usize = 16;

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
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),
    #[error("Tauri error: {0}")]
    Tauri(#[from] tauri::Error),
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

#[derive(Debug, Clone)]
pub struct UiPaths {
    pub root: PathBuf,
    pub releases: PathBuf,
    pub staging: PathBuf,
    pub active: PathBuf,
}

impl UiPaths {
    pub fn from_app(app: &AppHandle) -> Result<Self, UiOtaError> {
        Ok(Self::from_root(app.path().app_local_data_dir()?.join("ui")))
    }

    pub fn from_root(root: PathBuf) -> Self {
        Self {
            releases: root.join("releases"),
            staging: root.join("staging"),
            active: root.join("active.json"),
            root,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiSelection {
    Cached(PathBuf),
    Bundled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveUi {
    pub version: String,
    pub sha256: String,
    pub directory: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiUpdateOutcome {
    Current,
    Updated { version: String },
}

#[derive(Debug, Default, Clone)]
pub struct UiOtaState {
    pending: Arc<Mutex<Option<String>>>,
}

impl UiOtaState {
    pub fn pending_version(&self) -> Option<String> {
        self.pending.lock().unwrap().clone()
    }

    fn record_activation(&self, version: &str) {
        let mut pending = self.pending.lock().unwrap();
        if pending.is_none() {
            *pending = Some(version.to_owned());
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BundledVersion {
    version: String,
}

pub fn parse_bundled_ui_version(bytes: &[u8]) -> Result<String, UiOtaError> {
    let bundled: BundledVersion = serde_json::from_slice(bytes)?;
    Ok(Version::parse(&bundled.version)?.to_string())
}

fn release_name(version: &str, hash: &str) -> String {
    format!("{version}-{}", &hash[..HASH_PREFIX_BYTES])
}

fn active_release(paths: &UiPaths, bundled_version: &str) -> Option<(ActiveUi, PathBuf)> {
    if fs::metadata(&paths.active).ok()?.len() > MAX_MANIFEST_BYTES {
        return None;
    }
    let marker: ActiveUi = serde_json::from_slice(&fs::read(&paths.active).ok()?).ok()?;
    let version = Version::parse(&marker.version).ok()?;
    if version.to_string() != marker.version || version < Version::parse(bundled_version).ok()? {
        return None;
    }
    if decode_sha256(&marker.sha256).is_err() || marker.sha256 != marker.sha256.to_lowercase() {
        return None;
    }
    let directory = Path::new("releases").join(release_name(&marker.version, &marker.sha256));
    if marker.directory != directory {
        return None;
    }
    let root = fs::canonicalize(&paths.root).ok()?;
    let releases = fs::canonicalize(&paths.releases).ok()?;
    if releases != root.join("releases") {
        return None;
    }
    let release = fs::canonicalize(paths.root.join(&directory)).ok()?;
    if release != releases.join(directory.file_name()?) {
        return None;
    }
    let index = fs::canonicalize(release.join("index.html")).ok()?;
    if !index.starts_with(&release) || !index.is_file() {
        return None;
    }
    Some((marker, release))
}

pub fn select_ui_at_startup(paths: &UiPaths, bundled_version: &str) -> UiSelection {
    match active_release(paths, bundled_version) {
        Some((_, directory)) => UiSelection::Cached(directory),
        None => UiSelection::Bundled,
    }
}

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct RemoveFileOnDrop(PathBuf);

impl Drop for RemoveFileOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(windows)]
fn replace_marker(source: &Path, target: &Path) -> Result<(), UiOtaError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    use windows_core::PCWSTR;

    let source: Vec<_> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let target: Vec<_> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        MoveFileExW(
            PCWSTR(source.as_ptr()),
            PCWSTR(target.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn replace_marker(source: &Path, target: &Path) -> Result<(), UiOtaError> {
    fs::rename(source, target)?;
    Ok(())
}

fn write_active_marker(paths: &UiPaths, active: &ActiveUi) -> Result<(), UiOtaError> {
    let temp = paths
        .root
        .join(format!(".active-{}.tmp", uuid::Uuid::new_v4()));
    let cleanup = RemoveFileOnDrop(temp.clone());
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(&serde_json::to_vec(active)?)?;
        file.sync_all()?;
    }
    replace_marker(&temp, &paths.active)?;
    drop(cleanup);
    Ok(())
}

fn reusable_release(paths: &UiPaths, active: &ActiveUi) -> bool {
    let target = paths.root.join(&active.directory);
    let Some(name) = active.directory.file_name() else {
        return false;
    };
    let Ok(releases) = fs::canonicalize(&paths.releases) else {
        return false;
    };
    let Ok(release) = fs::canonicalize(&target) else {
        return false;
    };
    if release != releases.join(name) {
        return false;
    }
    let metadata = target.join(".ui-release.json");
    if !fs::symlink_metadata(&metadata).is_ok_and(|entry| entry.file_type().is_file())
        || !fs::metadata(&metadata).is_ok_and(|entry| entry.len() <= MAX_MANIFEST_BYTES)
    {
        return false;
    }
    let Ok(saved) = fs::read(&metadata) else {
        return false;
    };
    let Ok(saved) = serde_json::from_slice::<ActiveUi>(&saved) else {
        return false;
    };
    if saved.version != active.version
        || saved.sha256 != active.sha256
        || saved.directory != active.directory
    {
        return false;
    }
    fs::canonicalize(target.join("index.html"))
        .is_ok_and(|index| index == release.join("index.html") && index.is_file())
}

pub fn activate_verified_release(
    paths: &UiPaths,
    baseline_version: &str,
    manifest: &UiManifest,
    bytes: &[u8],
    state: &UiOtaState,
) -> Result<UiUpdateOutcome, UiOtaError> {
    let current_version = active_release(paths, baseline_version)
        .map(|(active, _)| active.version)
        .unwrap_or_else(|| baseline_version.to_owned());
    let version = manifest.version.to_string();
    if !is_newer_ui_version(&version, &current_version)? {
        return Ok(UiUpdateOutcome::Current);
    }
    let sha256 = hex::encode(decode_sha256(&manifest.sha256)?);
    fs::create_dir_all(&paths.releases)?;
    fs::create_dir_all(&paths.staging)?;
    let root = fs::canonicalize(&paths.root)?;
    if fs::canonicalize(&paths.releases)? != root.join("releases")
        || fs::canonicalize(&paths.staging)? != root.join("staging")
    {
        return Err(UiOtaError::InvalidPath);
    }
    let active = ActiveUi {
        version: version.clone(),
        directory: Path::new("releases").join(release_name(&version, &sha256)),
        sha256,
    };
    let staging = paths.staging.join(uuid::Uuid::new_v4().to_string());
    extract_verified_zip(bytes, &manifest.sha256, &staging, ArchiveLimits::default())?;
    let mut cleanup = RemoveOnDrop(staging.clone());
    {
        let mut metadata = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(staging.join(".ui-release.json"))?;
        metadata.write_all(&serde_json::to_vec(&active)?)?;
        metadata.sync_all()?;
    }
    let target = paths.root.join(&active.directory);
    if fs::symlink_metadata(&target).is_ok() {
        if !reusable_release(paths, &active) {
            return Err(UiOtaError::DestinationExists);
        }
    } else {
        fs::rename(&staging, &target)?;
        cleanup.0 = PathBuf::new();
    }
    write_active_marker(paths, &active)?;
    state.record_activation(&version);
    Ok(UiUpdateOutcome::Updated { version })
}

#[derive(Clone)]
pub struct UiOtaService {
    paths: UiPaths,
    state: UiOtaState,
    client: reqwest::Client,
}

impl UiOtaService {
    pub fn new(paths: UiPaths, state: UiOtaState) -> Result<Self, UiOtaError> {
        let client = reqwest::Client::builder()
            .https_only(true)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.url().scheme() != "https" || attempt.previous().len() >= 5 {
                    attempt.error("unsafe UI update redirect")
                } else {
                    attempt.follow()
                }
            }))
            .build()?;
        Ok(Self {
            paths,
            state,
            client,
        })
    }

    async fn get_bounded(&self, url: Url, limit: u64) -> Result<Vec<u8>, UiOtaError> {
        let mut response = self.client.get(url).send().await?.error_for_status()?;
        if response
            .content_length()
            .is_some_and(|length| length > limit)
        {
            return Err(UiOtaError::ArchiveLimit);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if (bytes.len() as u64)
                .checked_add(chunk.len() as u64)
                .is_none_or(|length| length > limit)
            {
                return Err(UiOtaError::ArchiveLimit);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    pub async fn check_and_activate(
        &self,
        baseline_version: &str,
    ) -> Result<UiUpdateOutcome, UiOtaError> {
        Version::parse(baseline_version)?;
        let manifest_url = Url::parse(UI_MANIFEST_URL).map_err(|_| UiOtaError::InvalidUrl)?;
        let bytes = self.get_bounded(manifest_url, MAX_MANIFEST_BYTES).await?;
        let manifest = parse_ui_manifest(&bytes)?;
        let current_version = active_release(&self.paths, baseline_version)
            .map(|(active, _)| active.version)
            .unwrap_or_else(|| baseline_version.to_owned());
        if !is_newer_ui_version(&manifest.version.to_string(), &current_version)? {
            return Ok(UiUpdateOutcome::Current);
        }
        let bytes = self
            .get_bounded(
                manifest.url.clone(),
                ArchiveLimits::default().max_archive_bytes,
            )
            .await?;
        activate_verified_release(
            &self.paths,
            baseline_version,
            &manifest,
            &bytes,
            &self.state,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::{Cursor, Write};
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    const GOOD_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    fn ui_zip() -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("index.html", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"verified release").unwrap();
        writer.finish().unwrap().into_inner()
    }

    fn manifest(version: &str, zip: &[u8]) -> UiManifest {
        UiManifest {
            version: Version::parse(version).unwrap(),
            url: Url::parse("https://chat.microbates.com/ui.zip").unwrap(),
            sha256: hex::encode(Sha256::digest(zip)),
        }
    }

    #[test]
    fn activates_release_only_for_next_startup_and_keeps_old_release() {
        let temp = tempdir().unwrap();
        let paths = UiPaths::from_root(temp.path().join("ui"));
        let state = UiOtaState::default();
        let zip = ui_zip();
        assert_eq!(select_ui_at_startup(&paths, "0.3.1"), UiSelection::Bundled);

        assert_eq!(
            activate_verified_release(&paths, "0.3.1", &manifest("0.3.2", &zip), &zip, &state)
                .unwrap(),
            UiUpdateOutcome::Updated {
                version: "0.3.2".into()
            }
        );
        let first = select_ui_at_startup(&paths, "0.3.1");
        let UiSelection::Cached(first_dir) = first else {
            panic!("new release must be selected on next startup")
        };
        assert_eq!(
            fs::read(first_dir.join("index.html")).unwrap(),
            b"verified release"
        );
        let active: ActiveUi = serde_json::from_slice(&fs::read(&paths.active).unwrap()).unwrap();
        assert_eq!(active.version, "0.3.2");
        assert_eq!(active.sha256, hex::encode(Sha256::digest(&zip)));
        assert!(!active.directory.is_absolute());
        assert_eq!(state.pending_version().as_deref(), Some("0.3.2"));

        let next_state = UiOtaState::default();
        activate_verified_release(&paths, "0.3.1", &manifest("0.3.3", &zip), &zip, &next_state)
            .unwrap();
        assert!(first_dir.join("index.html").is_file());
        assert_ne!(
            select_ui_at_startup(&paths, "0.3.1"),
            UiSelection::Cached(first_dir)
        );
    }

    #[test]
    fn ignores_malformed_escaping_and_missing_cache_markers() {
        let temp = tempdir().unwrap();
        let paths = UiPaths::from_root(temp.path().join("ui"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::create_dir_all(temp.path().join("outside")).unwrap();
        fs::write(temp.path().join("outside/index.html"), b"outside").unwrap();
        let incomplete = paths.releases.join("0.4.0-0000000000000000");
        fs::create_dir_all(&incomplete).unwrap();
        let marker = |directory: PathBuf| {
            serde_json::to_vec(&ActiveUi {
                version: "0.4.0".into(),
                sha256: GOOD_HASH.into(),
                directory,
            })
            .unwrap()
        };
        for marker in [
            b"not-json".to_vec(),
            marker(Path::new("..").join("outside")),
            marker(temp.path().join("outside")),
            marker(Path::new("releases").join("0.4.0-0000000000000000")),
        ] {
            fs::write(&paths.active, &marker).unwrap();
            assert_eq!(select_ui_at_startup(&paths, "0.3.1"), UiSelection::Bundled);
            assert_eq!(fs::read(&paths.active).unwrap(), marker);
        }
    }

    #[test]
    fn older_manifest_and_broken_zip_preserve_active_marker_bytes() {
        let temp = tempdir().unwrap();
        let paths = UiPaths::from_root(temp.path().join("ui"));
        let zip = ui_zip();
        activate_verified_release(
            &paths,
            "0.3.1",
            &manifest("0.3.2", &zip),
            &zip,
            &UiOtaState::default(),
        )
        .unwrap();
        let before = fs::read(&paths.active).unwrap();
        let state = UiOtaState::default();
        assert_eq!(
            activate_verified_release(&paths, "0.3.1", &manifest("0.3.1", &zip), &zip, &state)
                .unwrap(),
            UiUpdateOutcome::Current
        );
        assert_eq!(fs::read(&paths.active).unwrap(), before);
        let corrupt_zip = b"invalid ZIP";
        assert!(matches!(
            activate_verified_release(
                &paths,
                "0.3.1",
                &manifest("0.3.3", corrupt_zip),
                corrupt_zip,
                &state,
            ),
            Err(UiOtaError::Zip(_))
        ));
        assert_eq!(fs::read(&paths.active).unwrap(), before);
        assert_eq!(state.pending_version(), None);
    }

    #[test]
    fn invalid_in_memory_manifest_hash_fails_without_panicking_or_writing_a_marker() {
        let temp = tempdir().unwrap();
        let paths = UiPaths::from_root(temp.path().join("ui"));
        let zip = ui_zip();
        let mut release = manifest("0.3.2", &zip);
        release.sha256 = "bad".into();
        let state = UiOtaState::default();
        assert!(matches!(
            activate_verified_release(&paths, "0.3.1", &release, &zip, &state),
            Err(UiOtaError::InvalidSha256)
        ));
        assert!(!paths.active.exists());
        assert_eq!(state.pending_version(), None);
    }

    #[test]
    fn repeated_active_version_does_not_replace_release_or_marker() {
        let temp = tempdir().unwrap();
        let paths = UiPaths::from_root(temp.path().join("ui"));
        let zip = ui_zip();
        let release = manifest("0.3.2", &zip);
        let state = UiOtaState::default();
        activate_verified_release(&paths, "0.3.1", &release, &zip, &state).unwrap();
        let UiSelection::Cached(dir) = select_ui_at_startup(&paths, "0.3.1") else {
            panic!("expected cached release")
        };
        fs::write(dir.join("keep.txt"), b"keep existing directory").unwrap();
        let before = fs::read(&paths.active).unwrap();
        assert_eq!(
            activate_verified_release(&paths, "0.3.1", &release, b"not a ZIP", &state).unwrap(),
            UiUpdateOutcome::Current
        );
        assert_eq!(fs::read(&paths.active).unwrap(), before);
        assert_eq!(
            fs::read(dir.join("keep.txt")).unwrap(),
            b"keep existing directory"
        );
        assert_eq!(state.pending_version().as_deref(), Some("0.3.2"));
    }

    #[test]
    fn interrupted_marker_swap_can_activate_an_existing_verified_release() {
        let temp = tempdir().unwrap();
        let paths = UiPaths::from_root(temp.path().join("ui"));
        let zip = ui_zip();
        let release = manifest("0.3.2", &zip);
        activate_verified_release(&paths, "0.3.1", &release, &zip, &UiOtaState::default()).unwrap();
        let UiSelection::Cached(dir) = select_ui_at_startup(&paths, "0.3.1") else {
            panic!("expected cached release")
        };
        fs::remove_file(&paths.active).unwrap();
        let state = UiOtaState::default();
        assert_eq!(
            activate_verified_release(&paths, "0.3.1", &release, &zip, &state).unwrap(),
            UiUpdateOutcome::Updated {
                version: "0.3.2".into()
            }
        );
        assert_eq!(
            select_ui_at_startup(&paths, "0.3.1"),
            UiSelection::Cached(dir)
        );
        assert_eq!(state.pending_version().as_deref(), Some("0.3.2"));
    }

    #[test]
    fn bundled_version_must_be_present_and_valid_semver() {
        assert_eq!(
            parse_bundled_ui_version(br#"{"version":"0.3.1"}"#).unwrap(),
            "0.3.1"
        );
        for bytes in [
            br#"{}"#.as_slice(),
            br#"{"version":"not-a-version"}"#,
            br#"{"version":"0.3.1","other":true}"#,
            b"broken json",
        ] {
            assert!(parse_bundled_ui_version(bytes).is_err());
        }
    }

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
