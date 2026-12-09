use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use zip::ZipArchive;

use super::{verify_sha256, UiOtaError};

#[derive(Debug, Clone, Copy)]
pub struct ArchiveLimits {
    pub max_archive_bytes: u64,
    pub max_entries: usize,
    pub max_entry_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_archive_bytes: 64 * 1024 * 1024,
            max_entries: 1024,
            max_entry_bytes: 32 * 1024 * 1024,
            max_total_bytes: 128 * 1024 * 1024,
        }
    }
}

struct Entry {
    index: usize,
    relative: PathBuf,
    is_dir: bool,
    size: u64,
}

type PlannedArchive<'a> = (ZipArchive<Cursor<&'a [u8]>>, Vec<Entry>);

fn relative_path(name: &str) -> Result<PathBuf, UiOtaError> {
    let name = name.replace('\\', "/");
    if name.contains('\0') {
        return Err(UiOtaError::InvalidPath);
    }
    let mut relative = PathBuf::new();
    for component in Path::new(&name).components() {
        match component {
            Component::CurDir => {}
            Component::Normal(segment) => {
                let part = segment.to_string_lossy();
                if part.contains([':', '<', '>', '"', '|', '?', '*'])
                    || part.ends_with(['.', ' '])
                    || part.split('.').next().is_some_and(|stem| {
                        matches!(
                            stem.to_ascii_uppercase().as_str(),
                            "CON"
                                | "PRN"
                                | "AUX"
                                | "NUL"
                                | "COM1"
                                | "COM2"
                                | "COM3"
                                | "COM4"
                                | "COM5"
                                | "COM6"
                                | "COM7"
                                | "COM8"
                                | "COM9"
                                | "LPT1"
                                | "LPT2"
                                | "LPT3"
                                | "LPT4"
                                | "LPT5"
                                | "LPT6"
                                | "LPT7"
                                | "LPT8"
                                | "LPT9"
                        )
                    })
                {
                    return Err(UiOtaError::InvalidPath);
                }
                relative.push(segment);
            }
            Component::Prefix(_) | Component::RootDir | Component::ParentDir => {
                return Err(UiOtaError::InvalidPath);
            }
        }
    }
    if relative.as_os_str().is_empty() {
        return Err(UiOtaError::InvalidPath);
    }
    Ok(relative)
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn plan(bytes: &[u8], limits: ArchiveLimits) -> Result<PlannedArchive<'_>, UiOtaError> {
    if bytes.len() as u64 > limits.max_archive_bytes {
        return Err(UiOtaError::ArchiveLimit);
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    if archive.has_duplicate_names() {
        return Err(UiOtaError::ConflictingPath);
    }
    if archive.len() > limits.max_entries {
        return Err(UiOtaError::ArchiveLimit);
    }
    archive.validate_header_consistency()?;
    let mut entries = Vec::with_capacity(archive.len());
    let mut seen = HashSet::new();
    let mut parents = HashSet::new();
    let mut files = HashSet::new();
    let mut total = 0u64;
    let mut has_index = false;
    for index in 0..archive.len() {
        let file = archive.by_index(index)?;
        // Unicode Path extras rewrite names before ZIP's duplicate-name check.
        if file
            .extra_data_fields()
            .any(|field| matches!(field, zip::ExtraField::UnicodePath(_)))
        {
            return Err(UiOtaError::InvalidPath);
        }
        let name = file.name()?;
        if file.enclosed_name().is_none() {
            return Err(UiOtaError::InvalidPath);
        }
        let relative = relative_path(&name)?;
        let normalized = key(&relative);
        if !seen.insert(normalized.clone()) {
            return Err(UiOtaError::ConflictingPath);
        }
        let is_dir = file.is_dir();
        let mode = file.unix_mode().unwrap_or_default() & 0o170000;
        if file.is_symlink()
            || (mode != 0 && mode != if is_dir { 0o040000 } else { 0o100000 })
            || (is_dir && file.size() != 0)
            || file.encrypted()
        {
            return Err(UiOtaError::UnsupportedEntry);
        }
        if !is_dir {
            if parents.contains(&normalized) {
                return Err(UiOtaError::ConflictingPath);
            }
            files.insert(normalized.clone());
        }
        for parent in relative
            .ancestors()
            .skip(1)
            .filter(|path| !path.as_os_str().is_empty())
        {
            let parent = key(parent);
            if files.contains(&parent) {
                return Err(UiOtaError::ConflictingPath);
            }
            parents.insert(parent);
        }
        if file.size() > limits.max_entry_bytes {
            return Err(UiOtaError::ArchiveLimit);
        }
        total = total
            .checked_add(file.size())
            .ok_or(UiOtaError::ArchiveLimit)?;
        if total > limits.max_total_bytes {
            return Err(UiOtaError::ArchiveLimit);
        }
        if relative == Path::new("index.html") && !is_dir {
            has_index = true;
        }
        entries.push(Entry {
            index,
            relative,
            is_dir,
            size: file.size(),
        });
    }
    if !has_index {
        return Err(UiOtaError::MissingIndex);
    }
    Ok((archive, entries))
}

static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(0);

struct StagingDir(PathBuf);

impl StagingDir {
    fn create(parent: &Path) -> Result<Self, UiOtaError> {
        for _ in 0..100 {
            let id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".ui-ota-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "no free UI staging directory",
        )
        .into())
    }
}

impl Drop for StagingDir {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

pub fn extract_verified_zip(
    bytes: &[u8],
    expected_sha256: &str,
    destination: &Path,
    limits: ArchiveLimits,
) -> Result<(), UiOtaError> {
    verify_sha256(bytes, expected_sha256)?;
    let (mut archive, entries) = plan(bytes, limits)?;
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent = fs::canonicalize(parent)?;
    let name = destination.file_name().ok_or(UiOtaError::InvalidPath)?;
    let target = parent.join(name);
    if fs::symlink_metadata(&target).is_ok() {
        return Err(UiOtaError::DestinationExists);
    }
    let mut staging = StagingDir::create(&parent)?;
    let canonical_staging = fs::canonicalize(&staging.0)?;
    let mut extracted = 0u64;
    let mut buffer = [0u8; 8192];
    for entry in entries {
        let output = canonical_staging.join(&entry.relative);
        if !output.starts_with(&canonical_staging) {
            return Err(UiOtaError::InvalidPath);
        }
        if entry.is_dir {
            fs::create_dir_all(&output)?;
            continue;
        }
        fs::create_dir_all(output.parent().ok_or(UiOtaError::InvalidPath)?)?;
        let mut output_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output)?;
        let mut file = archive.by_index(entry.index)?;
        let mut entry_bytes = 0u64;
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            entry_bytes = entry_bytes
                .checked_add(read as u64)
                .ok_or(UiOtaError::ArchiveLimit)?;
            extracted = extracted
                .checked_add(read as u64)
                .ok_or(UiOtaError::ArchiveLimit)?;
            if entry_bytes > limits.max_entry_bytes || extracted > limits.max_total_bytes {
                return Err(UiOtaError::ArchiveLimit);
            }
            output_file.write_all(&buffer[..read])?;
        }
        if entry_bytes != entry.size {
            return Err(UiOtaError::ArchiveLimit);
        }
    }
    if !canonical_staging.join("index.html").is_file() {
        return Err(UiOtaError::MissingIndex);
    }
    if fs::symlink_metadata(&target).is_ok() {
        return Err(UiOtaError::DestinationExists);
    }
    fs::rename(&staging.0, target)?;
    staging.0 = PathBuf::new();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    enum Fixture<'a> {
        File(&'a str, &'a [u8]),
        Deflated(&'a str, &'a [u8]),
        Dir(&'a str),
        Symlink(&'a str, &'a str),
        Special(&'a str),
    }

    fn archive(entries: &[Fixture<'_>]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for entry in entries {
            match entry {
                Fixture::File(name, bytes) => {
                    writer
                        .start_file(
                            name,
                            SimpleFileOptions::default()
                                .compression_method(zip::CompressionMethod::Stored),
                        )
                        .unwrap();
                    writer.write_all(bytes).unwrap();
                }
                Fixture::Dir(name) => {
                    writer
                        .add_directory(*name, SimpleFileOptions::default())
                        .unwrap();
                }
                Fixture::Deflated(name, bytes) => {
                    writer
                        .start_file(
                            name,
                            SimpleFileOptions::default()
                                .compression_method(zip::CompressionMethod::Deflated),
                        )
                        .unwrap();
                    writer.write_all(bytes).unwrap();
                }
                Fixture::Symlink(name, target) => {
                    writer
                        .add_symlink(name, target, SimpleFileOptions::default())
                        .unwrap();
                }
                Fixture::Special(name) => {
                    writer
                        .start_file(
                            name,
                            SimpleFileOptions::default()
                                .system(zip::System::Unix)
                                .external_attributes(0o020644 << 16),
                        )
                        .unwrap();
                }
            }
        }
        writer.finish().unwrap().into_inner()
    }

    fn extract(bytes: &[u8], destination: &Path, limits: ArchiveLimits) -> Result<(), UiOtaError> {
        let hash = hex::encode(sha2::Sha256::digest(bytes));
        extract_verified_zip(bytes, &hash, destination, limits)
    }

    #[test]
    fn extracts_valid_archive_and_rejects_wrong_digest_before_opening_zip() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("accepted");
        let bytes = archive(&[
            Fixture::Dir("assets/"),
            Fixture::File("index.html", b"<main>ui</main>"),
            Fixture::Deflated("assets/app.js", b"start()"),
        ]);
        extract(&bytes, &destination, ArchiveLimits::default()).unwrap();
        assert_eq!(
            std::fs::read(destination.join("index.html")).unwrap(),
            b"<main>ui</main>"
        );
        assert_eq!(
            std::fs::read(destination.join("assets/app.js")).unwrap(),
            b"start()"
        );

        let invalid = root.path().join("invalid");
        assert!(matches!(
            extract_verified_zip(
                b"not a zip",
                &"00".repeat(32),
                &invalid,
                ArchiveLimits::default()
            ),
            Err(UiOtaError::HashMismatch)
        ));
        assert!(!invalid.exists());
    }

    #[test]
    fn refuses_unsafe_or_conflicting_paths_without_publishing() {
        for (case, entries) in [
            vec![
                Fixture::File("index.html", b"ok"),
                Fixture::File("../escape", b"bad"),
            ],
            vec![
                Fixture::File("index.html", b"ok"),
                Fixture::File("/absolute", b"bad"),
            ],
            vec![
                Fixture::File("index.html", b"ok"),
                Fixture::File("C:\\escape", b"bad"),
            ],
            vec![
                Fixture::File("./index.html", b"ok"),
                Fixture::File("index.html", b"bad"),
            ],
            vec![
                Fixture::File("index.html", b"ok"),
                Fixture::File("Index.html", b"bad"),
            ],
            vec![
                Fixture::File("index.html", b"ok"),
                Fixture::File("assets\\app.js", b"first"),
                Fixture::File("assets/app.js", b"second"),
            ],
            vec![
                Fixture::File("index.html", b"ok"),
                Fixture::File("index.html/a", b"bad"),
            ],
            vec![
                Fixture::File("index.html", b"ok"),
                Fixture::File("a/b", b"first"),
                Fixture::File("a", b"second"),
            ],
            vec![
                Fixture::File("index.html", b"ok"),
                Fixture::Symlink("link", "../escape"),
            ],
            vec![
                Fixture::File("index.html", b"ok"),
                Fixture::Special("device"),
            ],
        ]
        .into_iter()
        .enumerate()
        {
            let root = tempfile::tempdir().unwrap();
            let destination = root.path().join("accepted");
            assert!(
                extract(&archive(&entries), &destination, ArchiveLimits::default()).is_err(),
                "unsafe archive case {case} was accepted"
            );
            assert!(!destination.exists());
            assert!(!root.path().join("escape").exists());
            assert!(!root.path().join("absolute").exists());
        }
    }

    #[test]
    fn enforces_entry_total_and_count_limits_and_root_index() {
        let entries = [
            Fixture::File("index.html", b"index"),
            Fixture::File("assets/app.js", b"content"),
        ];
        let bytes = archive(&entries);
        for limits in [
            ArchiveLimits {
                max_entry_bytes: 4,
                ..ArchiveLimits::default()
            },
            ArchiveLimits {
                max_total_bytes: 10,
                ..ArchiveLimits::default()
            },
            ArchiveLimits {
                max_entries: 1,
                ..ArchiveLimits::default()
            },
        ] {
            let root = tempfile::tempdir().unwrap();
            let destination = root.path().join("accepted");
            assert!(extract(&bytes, &destination, limits).is_err());
            assert!(!destination.exists());
        }
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("accepted");
        assert!(extract(
            &archive(&[Fixture::File("assets/app.js", b"app")]),
            &destination,
            ArchiveLimits::default()
        )
        .is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn refuses_deflate_expansion_over_entry_and_aggregate_limits() {
        let root = tempfile::tempdir().unwrap();
        let expanded = vec![b'x'; 64 * 1024];
        let bytes = archive(&[
            Fixture::File("index.html", b"ok"),
            Fixture::Deflated("assets/bomb.js", &expanded),
        ]);
        assert!(bytes.len() < 4096);
        let destination = root.path().join("entry");
        assert!(matches!(
            extract(
                &bytes,
                &destination,
                ArchiveLimits {
                    max_entry_bytes: 4096,
                    ..ArchiveLimits::default()
                }
            ),
            Err(UiOtaError::ArchiveLimit)
        ));
        assert!(!destination.exists());

        let bytes = archive(&[
            Fixture::File("index.html", b"ok"),
            Fixture::Deflated("assets/a.js", &expanded[..8192]),
            Fixture::Deflated("assets/b.js", &expanded[..8192]),
        ]);
        assert!(bytes.len() < 4096);
        let destination = root.path().join("aggregate");
        assert!(matches!(
            extract(
                &bytes,
                &destination,
                ArchiveLimits {
                    max_entry_bytes: 8192,
                    max_total_bytes: 12 * 1024,
                    ..ArchiveLimits::default()
                }
            ),
            Err(UiOtaError::ArchiveLimit)
        ));
        assert!(!destination.exists());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }

    #[test]
    fn refuses_duplicate_raw_names_hidden_by_the_zip_index() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("accepted");
        let mut bytes = archive(&[
            Fixture::File("index.html", b"ok"),
            Fixture::File("a.txt", b"first"),
            Fixture::File("b.txt", b"second"),
        ]);
        for offset in 0..=bytes.len() - b"b.txt".len() {
            if &bytes[offset..offset + b"b.txt".len()] == b"b.txt" {
                bytes[offset..offset + b"b.txt".len()].copy_from_slice(b"a.txt");
            }
        }
        let zip = ZipArchive::new(Cursor::new(&bytes)).unwrap();
        assert!(zip.has_duplicate_names());
        assert!(matches!(
            extract(&bytes, &destination, ArchiveLimits::default()),
            Err(UiOtaError::ConflictingPath)
        ));
        assert!(!destination.exists());
    }

    #[test]
    fn refuses_local_filename_that_disagrees_with_safe_central_name() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("accepted");
        let mut bytes = archive(&[
            Fixture::File("index.html", b"ok"),
            Fixture::File("safe.txt", b"payload"),
        ]);
        let offset = bytes
            .windows(b"safe.txt".len())
            .position(|slice| slice == b"safe.txt")
            .unwrap();
        bytes[offset..offset + b"safe.txt".len()].copy_from_slice(b"../x.txt");
        assert!(matches!(
            extract(&bytes, &destination, ArchiveLimits::default()),
            Err(UiOtaError::Zip(_))
        ));
        assert!(!destination.exists());
        assert!(!root.path().join("x.txt").exists());
    }

    #[test]
    fn refuses_unicode_path_override_concealing_duplicate_raw_names() {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("index.html", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"ok").unwrap();
        writer
            .start_file("cafe.txt", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"first").unwrap();

        let mut options = SimpleFileOptions::default().into_full_options();
        let mut unicode_path = vec![1, 0x40, 0x75, 0x63, 0x3a]; // CRC-32 of "cafe.txt".
        unicode_path.extend_from_slice("café.txt".as_bytes());
        options
            .add_extra_field(0x7075, unicode_path, false)
            .unwrap();
        writer.start_file("safe.txt", options).unwrap();
        writer.write_all(b"second").unwrap();
        let mut bytes = writer.finish().unwrap().into_inner();
        let mut replaced = 0;
        for offset in 0..=bytes.len() - b"safe.txt".len() {
            if &bytes[offset..offset + b"safe.txt".len()] == b"safe.txt" {
                bytes[offset..offset + b"safe.txt".len()].copy_from_slice(b"cafe.txt");
                replaced += 1;
            }
        }
        assert_eq!(replaced, 2);
        let zip = ZipArchive::new(Cursor::new(&bytes)).unwrap();
        assert!(!zip.has_duplicate_names());
        assert!(zip.file_names().any(|name| name.unwrap() == "café.txt"));

        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("accepted");
        assert!(matches!(
            extract(&bytes, &destination, ArchiveLimits::default()),
            Err(UiOtaError::InvalidPath)
        ));
        assert!(!destination.exists());
    }

    #[test]
    fn cleans_staging_after_a_late_read_failure_and_preserves_existing_destination() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("accepted");
        let bytes = archive(&[
            Fixture::File("index.html", b"ok"),
            Fixture::File("assets/broken.js", b"unique payload to corrupt"),
        ]);
        let mut corrupt = bytes.clone();
        let needle = b"unique payload to corrupt";
        let offset = corrupt
            .windows(needle.len())
            .position(|slice| slice == needle)
            .unwrap();
        corrupt[offset] ^= 0x01;
        assert!(extract(&corrupt, &destination, ArchiveLimits::default()).is_err());
        assert!(!destination.exists());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);

        std::fs::create_dir(&destination).unwrap();
        std::fs::write(destination.join("keep.txt"), b"keep").unwrap();
        assert!(extract(&bytes, &destination, ArchiveLimits::default()).is_err());
        assert_eq!(
            std::fs::read(destination.join("keep.txt")).unwrap(),
            b"keep"
        );
    }
}
