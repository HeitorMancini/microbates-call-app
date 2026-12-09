use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::Path,
};

use sha2::{Digest, Sha256};

use super::{ArchiveLimits, UiOtaError};

fn open_regular_file(path: &Path) -> Result<File, UiOtaError> {
    #[cfg(windows)]
    {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows::Win32::{
            Foundation::HANDLE,
            Storage::FileSystem::{
                GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
                FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
            },
        };

        let file = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(path)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        unsafe {
            GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info)
                .map_err(|error| io::Error::other(error.to_string()))?;
        }
        if info.nNumberOfLinks != 1 || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(UiOtaError::UnsupportedEntry);
        }
        Ok(file)
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;

        let file = OpenOptions::new().read(true).open(path)?;
        if file.metadata()?.nlink() != 1 {
            return Err(UiOtaError::UnsupportedEntry);
        }
        Ok(file)
    }

    #[cfg(not(any(windows, unix)))]
    {
        Ok(File::open(path)?)
    }
}

pub(super) fn fingerprint(root: &Path) -> Result<String, UiOtaError> {
    let root = root.canonicalize()?;
    let limits = ArchiveLimits::default();
    let mut pending = vec![fs::read_dir(&root)?];
    let mut inventory = BTreeMap::new();
    let mut entries = 0;
    let mut total = 0;

    while let Some(dir) = pending.last_mut() {
        let Some(entry) = dir.next() else {
            pending.pop();
            continue;
        };
        let entry = entry?;
        entries += 1;
        if entries > limits.max_entries {
            return Err(UiOtaError::ArchiveLimit);
        }
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_symlink() || path.canonicalize()? != path {
            return Err(UiOtaError::InvalidPath);
        }
        let relative = path
            .strip_prefix(&root)
            .map_err(|_| UiOtaError::InvalidPath)?;
        if kind.is_dir() {
            inventory.insert(relative.to_owned(), None);
            pending.push(fs::read_dir(path)?);
            continue;
        }
        if !kind.is_file() {
            return Err(UiOtaError::UnsupportedEntry);
        }
        let limit = limits.max_entry_bytes.min(limits.max_total_bytes - total);
        let mut digest = Sha256::new();
        let size = io::copy(&mut open_regular_file(&path)?.take(limit + 1), &mut digest)?;
        if size > limit {
            return Err(UiOtaError::ArchiveLimit);
        }
        total += size;
        inventory.insert(relative.to_owned(), Some(hex::encode(digest.finalize())));
    }

    if !matches!(inventory.get(Path::new("index.html")), Some(Some(_))) {
        return Err(UiOtaError::MissingIndex);
    }
    // Include paths as well as contents in an order independent of directory enumeration.
    Ok(hex::encode(Sha256::digest(serde_json::to_vec(&inventory)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_rejects_too_many_directories() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("index.html"), b"index").unwrap();
        for index in 0..=ArchiveLimits::default().max_entries {
            fs::create_dir(temp.path().join(format!("dir-{index}"))).unwrap();
        }

        assert!(matches!(
            fingerprint(temp.path()),
            Err(UiOtaError::ArchiveLimit)
        ));
    }

    #[test]
    fn fingerprint_rejects_hardlinked_files() {
        let temp = tempfile::tempdir().unwrap();
        let index = temp.path().join("index.html");
        fs::write(&index, b"index").unwrap();
        fs::hard_link(&index, temp.path().join("index-copy.html")).unwrap();

        assert!(matches!(
            fingerprint(temp.path()),
            Err(UiOtaError::UnsupportedEntry)
        ));
    }

    #[test]
    fn fingerprint_changes_when_empty_directory_is_added() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("index.html"), b"index").unwrap();
        let before = fingerprint(temp.path()).unwrap();
        fs::create_dir(temp.path().join("empty")).unwrap();

        assert_ne!(fingerprint(temp.path()).unwrap(), before);
    }
}
