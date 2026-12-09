use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

use sha2::{Digest, Sha256};

use super::{ArchiveLimits, UiOtaError};

pub(super) fn fingerprint(root: &Path) -> Result<String, UiOtaError> {
    let root = root.canonicalize()?;
    let limits = ArchiveLimits::default();
    let mut pending = vec![fs::read_dir(&root)?];
    let mut files = BTreeMap::new();
    let mut total = 0;

    while let Some(dir) = pending.last_mut() {
        let Some(entry) = dir.next() else {
            pending.pop();
            continue;
        };
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_symlink() || path.canonicalize()? != path {
            return Err(UiOtaError::InvalidPath);
        }
        if kind.is_dir() {
            pending.push(fs::read_dir(path)?);
            continue;
        }
        if !kind.is_file() {
            return Err(UiOtaError::UnsupportedEntry);
        }
        if files.len() == limits.max_entries {
            return Err(UiOtaError::ArchiveLimit);
        }
        let limit = limits.max_entry_bytes.min(limits.max_total_bytes - total);
        let mut digest = Sha256::new();
        let size = io::copy(&mut File::open(&path)?.take(limit + 1), &mut digest)?;
        if size > limit {
            return Err(UiOtaError::ArchiveLimit);
        }
        total += size;
        let relative = path
            .strip_prefix(&root)
            .map_err(|_| UiOtaError::InvalidPath)?;
        files.insert(relative.to_owned(), hex::encode(digest.finalize()));
    }

    if !files.contains_key(Path::new("index.html")) {
        return Err(UiOtaError::MissingIndex);
    }
    // Include paths as well as contents in an order independent of directory enumeration.
    Ok(hex::encode(Sha256::digest(serde_json::to_vec(&files)?)))
}
