//! The upload queue's file, `uploads.json` in the app-data folder (not the data folder: it
//! says where this computer's uploads are, and a second computer sharing the data folder
//! must not think its rides are uploaded). Written whole each time, to a temporary file
//! that's renamed over it. A file that can't be read is renamed `uploads.json.bad` and the
//! queue starts empty, so one bad write never stops uploads for good.
//!
//! Also reads a ride's `.fit` for upload.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::safe_write::write_atomically;

/// The file's name in the app-data folder.
pub const UPLOADS_FILE: &str = "uploads.json";
/// The file format written now.
const VERSION: u32 = 1;
/// Larger files aren't ride files from this app (four hours at one sample a second is
/// well under 2 MB).
const MAX_RIDE_FILE: u64 = 64 * 1024 * 1024;

#[derive(Serialize)]
struct Written<'a, T> {
    version: u32,
    rides: &'a [T],
}

#[derive(Deserialize)]
struct Read<T> {
    version: u32,
    rides: Vec<T>,
}

/// What loading the queue found.
#[derive(Debug)]
pub struct Loaded<T> {
    pub rides: Vec<T>,
    /// Something the rider should know: the file couldn't be read and was set aside.
    pub problem: Option<String>,
}

/// The queue file at `app_data`.
pub fn uploads_path(app_data: &Path) -> PathBuf {
    app_data.join(UPLOADS_FILE)
}

/// Read the queue. A missing file is an empty queue.
pub fn load_uploads<T: DeserializeOwned>(path: &Path) -> Loaded<T> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Loaded {
                rides: Vec::new(),
                problem: None,
            }
        }
        Err(e) => {
            return Loaded {
                rides: Vec::new(),
                problem: Some(format!("couldn't read {}: {e}", path.display())),
            }
        }
    };
    let why = match serde_json::from_str::<Read<T>>(&text) {
        Ok(read) if read.version == VERSION => {
            return Loaded {
                rides: read.rides,
                problem: None,
            }
        }
        Ok(read) => format!("it's version {}, from a newer app", read.version),
        Err(e) => e.to_string(),
    };
    let bad = path.with_extension("json.bad");
    let set_aside = match fs::rename(path, &bad) {
        Ok(()) => format!("it was renamed {}", bad.display()),
        Err(e) => format!("and couldn't be renamed ({e})"),
    };
    Loaded {
        rides: Vec::new(),
        problem: Some(format!(
            "The upload list couldn't be read ({why}); {set_aside}. Rides it listed can be uploaded again from History."
        )),
    }
}

/// Write the queue.
pub fn save_uploads<T: Serialize>(path: &Path, rides: &[T]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let text = serde_json::to_vec_pretty(&Written {
        version: VERSION,
        rides,
    })
    .map_err(io::Error::other)?;
    write_atomically(path, &text)
}

/// A ride's `.fit`, to upload.
pub fn read_ride_for_upload(path: &Path) -> Result<Vec<u8>, String> {
    let size = fs::metadata(path)
        .map_err(|e| format!("couldn't read {}: {e}", path.display()))?
        .len();
    if size > MAX_RIDE_FILE {
        return Err(format!(
            "{} is {} MB, too big to be a ride file",
            path.display(),
            size / (1024 * 1024)
        ));
    }
    fs::read(path).map_err(|e| format!("couldn't read {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Entry {
        name: String,
    }

    fn entry(name: &str) -> Entry {
        Entry {
            name: name.to_string(),
        }
    }

    #[test]
    fn a_missing_file_is_an_empty_queue() {
        let dir = tempfile::tempdir().unwrap();
        let loaded: Loaded<Entry> = load_uploads(&uploads_path(dir.path()));
        assert!(loaded.rides.is_empty());
        assert_eq!(loaded.problem, None);
    }

    #[test]
    fn the_queue_reads_back_what_was_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = uploads_path(&dir.path().join("new folder"));
        save_uploads(&path, &[entry("a"), entry("b")]).unwrap();
        let loaded: Loaded<Entry> = load_uploads(&path);
        assert_eq!(loaded.rides, vec![entry("a"), entry("b")]);
        assert_eq!(loaded.problem, None);
        // Only the file itself is left: no temporary files.
        let names: Vec<_> = fs::read_dir(path.parent().unwrap()).unwrap().collect();
        assert_eq!(names.len(), 1);
    }

    #[test]
    fn a_file_that_cant_be_read_is_set_aside_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = uploads_path(dir.path());
        fs::write(&path, b"{\"version\":1,\"rides\":[").unwrap();
        let loaded: Loaded<Entry> = load_uploads(&path);
        assert!(loaded.rides.is_empty());
        let problem = loaded.problem.unwrap();
        assert!(problem.contains("uploads.json.bad"), "{problem}");
        assert!(!path.exists());
        assert_eq!(
            fs::read(dir.path().join("uploads.json.bad")).unwrap(),
            b"{\"version\":1,\"rides\":["
        );

        fs::write(&path, b"{\"version\":2,\"rides\":[]}").unwrap();
        let loaded: Loaded<Entry> = load_uploads(&path);
        assert!(loaded.problem.unwrap().contains("version 2"));
    }

    #[test]
    fn ride_files_are_read_whole_and_a_missing_one_says_which() {
        let dir = tempfile::tempdir().unwrap();
        let ride = dir.path().join("ride.fit");
        fs::write(&ride, [1u8, 2, 3]).unwrap();
        assert_eq!(read_ride_for_upload(&ride).unwrap(), vec![1, 2, 3]);
        let missing = read_ride_for_upload(&dir.path().join("gone.fit")).unwrap_err();
        assert!(missing.contains("gone.fit"), "{missing}");
    }
}
