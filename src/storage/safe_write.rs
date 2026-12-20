//! Writes that never leave half a file behind.
//!
//! The data folder may sit in a folder a sync client (iCloud Drive, OneDrive, Dropbox)
//! uploads. A file is written to a temporary name in the same folder, flushed to disk and
//! then renamed over the target, so the target is always either the old file or the whole
//! new one.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Makes temporary names unique within this process.
static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `contents` to `path`, replacing it if it exists.
pub fn write_atomically(path: &Path, contents: &[u8]) -> io::Result<()> {
    let temp = temp_path(path)?;
    let result = write_and_sync(&temp, contents).and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        // Best effort: don't leave the temporary file behind.
        let _ = fs::remove_file(&temp);
    }
    result
}

/// A hidden name next to `path`, e.g. `.settings.toml.1234-0.tmp`.
fn temp_path(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} has no file name", path.display()),
        )
    })?;
    let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_name = format!(
        ".{}.{}-{unique}.tmp",
        name.to_string_lossy(),
        std::process::id()
    );
    Ok(path.with_file_name(temp_name))
}

fn write_and_sync(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn writes_a_new_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        write_atomically(&path, b"ftp = 250\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "ftp = 250\n");
        assert_eq!(entries(dir.path()), ["settings.toml"]);
    }

    #[test]
    fn replaces_an_existing_file_and_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        fs::write(&path, "old").unwrap();
        write_atomically(&path, b"new").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(entries(dir.path()), ["settings.toml"]);
    }

    #[test]
    fn a_failed_write_keeps_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        // The target is a directory, so the rename fails after the temporary file is written.
        let path = dir.path().join("rides");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("keep.fit"), "ride").unwrap();

        assert!(write_atomically(&path, b"new").is_err());
        assert_eq!(fs::read_to_string(path.join("keep.fit")).unwrap(), "ride");
        assert_eq!(entries(dir.path()), ["rides"]);
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing").join("settings.toml");
        assert!(write_atomically(&path, b"x").is_err());
    }
}
