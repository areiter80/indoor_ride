//! The data folder the rider chose: `settings.toml`, `workouts/` and `rides/`.
//!
//! Plain files here are the source of truth. Every write goes through
//! `safe_write::write_atomically`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};
use thiserror::Error;

use crate::workouts::import::FileKind;

use super::key_map::key_map_html;
use super::safe_write::write_atomically;
use super::settings::{KeySettings, Settings, SettingsError};

/// The settings file at the top of the data folder.
pub const SETTINGS_FILE: &str = "settings.toml";
/// Where workouts live (subfolders allowed).
pub const WORKOUTS_DIR: &str = "workouts";
/// Inside `workouts/`: imported files as received.
pub const ORIGINALS_DIR: &str = "originals";
/// Folders inside `workouts/` that hold no library workouts: the originals, and the raw
/// downloads `tools/garmin_pull.py` keeps beside the shorthand it writes.
pub(crate) const NOT_LIBRARY: [&str; 2] = [ORIGINALS_DIR, "garmin/raw"];
/// Where finished rides are saved as `.fit` files.
pub const RIDES_DIR: &str = "rides";
/// The printable key map, written on request.
pub const KEY_MAP_FILE: &str = "key-map.html";

/// Why the data folder couldn't be read or written.
#[derive(Debug, Error)]
pub enum DataFolderError {
    #[error("{action} {}: {source}", path.display())]
    Io {
        action: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    #[error("{}: {source}", path.display())]
    Settings {
        path: PathBuf,
        source: SettingsError,
    },
}

/// A workout file found in `workouts/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkoutFile {
    /// Full path
    pub path: PathBuf,
    /// Path relative to `workouts/`, for display
    pub relative: String,
}

impl WorkoutFile {
    /// The file name without its extension: the workout's name.
    pub fn name(&self) -> String {
        self.path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.relative.clone())
    }
}

/// An open data folder.
#[derive(Debug, Clone)]
pub struct DataFolder {
    root: PathBuf,
}

impl DataFolder {
    /// Open the data folder at `root`, creating it and anything missing in it. A new
    /// `settings.toml` is written from `seed`; an existing one is read and must be valid.
    pub fn open(
        root: &Path,
        seed: impl FnOnce() -> Settings,
    ) -> Result<(DataFolder, Settings), DataFolderError> {
        let folder = DataFolder {
            root: root.to_path_buf(),
        };
        for dir in [
            folder.root.clone(),
            folder.workouts_dir(),
            folder.rides_dir(),
        ] {
            fs::create_dir_all(&dir).map_err(|source| DataFolderError::Io {
                action: "Could not create",
                path: dir.clone(),
                source,
            })?;
        }

        let settings_path = folder.settings_path();
        let settings = if settings_path.exists() {
            folder.load_settings()?
        } else {
            let settings = seed();
            folder.save_settings(&settings)?;
            settings
        };
        Ok((folder, settings))
    }

    /// The folder itself.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `workouts/`
    pub fn workouts_dir(&self) -> PathBuf {
        self.root.join(WORKOUTS_DIR)
    }

    /// `workouts/originals/`
    pub fn originals_dir(&self) -> PathBuf {
        self.workouts_dir().join(ORIGINALS_DIR)
    }

    /// `rides/`
    pub fn rides_dir(&self) -> PathBuf {
        self.root.join(RIDES_DIR)
    }

    fn settings_path(&self) -> PathBuf {
        self.root.join(SETTINGS_FILE)
    }

    /// Read and check `settings.toml`.
    pub fn load_settings(&self) -> Result<Settings, DataFolderError> {
        let path = self.settings_path();
        let text = fs::read_to_string(&path).map_err(|source| DataFolderError::Io {
            action: "Could not read",
            path: path.clone(),
            source,
        })?;
        Settings::from_toml(&text).map_err(|source| DataFolderError::Settings { path, source })
    }

    /// Check and write `settings.toml`.
    pub fn save_settings(&self, settings: &Settings) -> Result<(), DataFolderError> {
        let path = self.settings_path();
        settings
            .validate()
            .map_err(|source| DataFolderError::Settings {
                path: path.clone(),
                source,
            })?;
        write_atomically(&path, settings.to_toml().as_bytes()).map_err(|source| {
            DataFolderError::Io {
                action: "Could not write",
                path,
                source,
            }
        })
    }

    /// Write the printable key map for `keys`, replacing the last one. Returns its path.
    pub fn write_key_map(&self, keys: &KeySettings) -> Result<PathBuf, DataFolderError> {
        let path = self.root.join(KEY_MAP_FILE);
        write_atomically(&path, key_map_html(keys).as_bytes()).map_err(|source| {
            DataFolderError::Io {
                action: "Could not write",
                path: path.clone(),
                source,
            }
        })?;
        Ok(path)
    }

    /// Save a finished ride's `.fit` file in `rides/`, named after its start time and
    /// title. An existing file is never replaced: a number is added instead. Returns the
    /// path written.
    pub fn save_ride(
        &self,
        started_at: DateTime<Local>,
        title: &str,
        fit: &[u8],
    ) -> Result<PathBuf, DataFolderError> {
        let stem = format!(
            "{} {}",
            started_at.format("%Y-%m-%d %H%M"),
            safe_file_stem(title, "Ride")
        );
        let dir = self.rides_dir();
        let path = (1..)
            .map(|n| match n {
                1 => dir.join(format!("{stem}.fit")),
                n => dir.join(format!("{stem} ({n}).fit")),
            })
            .find(|p| !p.exists())
            .unwrap_or_else(|| dir.join(format!("{stem}.fit")));
        write_atomically(&path, fit).map_err(|source| DataFolderError::Io {
            action: "Could not write",
            path: path.clone(),
            source,
        })?;
        Ok(path)
    }

    /// Every workout file under `workouts/` (any format this app reads, and `.zwo` files
    /// so it can say it doesn't), sorted by relative path. `originals/`, `garmin/raw/`
    /// and hidden files are left out.
    pub fn list_workouts(&self) -> Result<Vec<WorkoutFile>, DataFolderError> {
        let root = self.workouts_dir();
        let mut found = Vec::new();
        let mut pending = vec![root.clone()];
        while let Some(dir) = pending.pop() {
            let entries = fs::read_dir(&dir).map_err(|source| DataFolderError::Io {
                action: "Could not list",
                path: dir.clone(),
                source,
            })?;
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let relative = relative_to(&path, &root);
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_dir() {
                    if !NOT_LIBRARY
                        .iter()
                        .any(|skip| relative.eq_ignore_ascii_case(skip))
                    {
                        pending.push(path);
                    }
                } else if file_type.is_file() && FileKind::of(&extension(&path)) != FileKind::Other
                {
                    found.push(WorkoutFile { path, relative });
                }
            }
        }
        found.sort_by_key(|w| w.relative.to_lowercase());
        Ok(found)
    }

    /// Read a workout file. Files bigger than any workout are refused.
    pub fn read_workout(&self, file: &WorkoutFile) -> Result<Vec<u8>, DataFolderError> {
        read_limited(&file.path)
    }
}

/// The most a workout file may hold; TrainerRoad's longest are a few kilobytes.
pub const MAX_WORKOUT_BYTES: u64 = 2 * 1024 * 1024;

/// Read a file of at most `MAX_WORKOUT_BYTES`.
pub(crate) fn read_limited(path: &Path) -> Result<Vec<u8>, DataFolderError> {
    let error = |source| DataFolderError::Io {
        action: "Could not read",
        path: path.to_path_buf(),
        source,
    };
    let size = fs::metadata(path).map_err(error)?.len();
    if size > MAX_WORKOUT_BYTES {
        return Err(error(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{size} bytes is too big for a workout file"),
        )));
    }
    fs::read(path).map_err(error)
}

/// `path` relative to `root`, with `/` between folders, for display.
pub(crate) fn relative_to(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// A path's extension, or "" if it has none.
pub(crate) fn extension(path: &Path) -> String {
    path.extension()
        .map(|ext| ext.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A title made safe for a file name on Windows and macOS; `fallback` if nothing is left.
pub(crate) fn safe_file_stem(title: &str, fallback: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let short: String = trimmed.chars().take(60).collect();
    if short.is_empty() {
        fallback.to_string()
    } else {
        short
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn open(dir: &Path) -> (DataFolder, Settings) {
        DataFolder::open(dir, Settings::default).unwrap()
    }

    #[test]
    fn the_key_map_is_written_to_the_folder_and_replaced_next_time() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, settings) = open(dir.path());
        let path = folder.write_key_map(&settings.keys).unwrap();
        assert_eq!(path, dir.path().join(KEY_MAP_FILE));
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("<kbd>Space</kbd>"));

        let mut keys = settings.keys.clone();
        keys.pause_resume = "P".to_string();
        assert_eq!(folder.write_key_map(&keys).unwrap(), path);
        let html = fs::read_to_string(&path).unwrap();
        assert!(html.contains("<kbd>P</kbd>") && !html.contains("<kbd>Space</kbd>"));
    }

    #[test]
    fn a_new_folder_gets_settings_workouts_and_rides() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Indoor Ride");
        let (folder, settings) = open(&root);

        assert_eq!(settings, Settings::default());
        assert!(root.join(SETTINGS_FILE).is_file());
        assert!(folder.workouts_dir().is_dir());
        assert!(folder.rides_dir().is_dir());
    }

    #[test]
    fn the_seed_is_used_only_for_a_new_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut seeded = Settings::default();
        seeded.rider.ftp_watts = 233;
        let (_, settings) = DataFolder::open(dir.path(), || seeded.clone()).unwrap();
        assert_eq!(settings.rider.ftp_watts, 233);

        let (_, again) = DataFolder::open(dir.path(), || panic!("must not seed again")).unwrap();
        assert_eq!(again.rider.ftp_watts, 233);
    }

    #[test]
    fn saved_settings_are_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, mut settings) = open(dir.path());
        settings.rider.ftp_watts = 275;
        folder.save_settings(&settings).unwrap();
        assert_eq!(folder.load_settings().unwrap().rider.ftp_watts, 275);
    }

    #[test]
    fn a_broken_settings_file_is_an_error_and_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        fs::write(&path, "[rider]\nftp_watts = \n").unwrap();

        let err = DataFolder::open(dir.path(), Settings::default).unwrap_err();
        assert!(matches!(err, DataFolderError::Settings { .. }), "{err}");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[rider]\nftp_watts = \n"
        );
    }

    #[test]
    fn invalid_settings_are_not_saved() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, mut settings) = open(dir.path());
        settings.power_limits.ceiling_watts = 9000;
        assert!(folder.save_settings(&settings).is_err());
        assert_eq!(
            folder.load_settings().unwrap().power_limits.ceiling_watts,
            800
        );
    }

    #[test]
    fn rides_are_named_by_time_and_title_and_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = open(dir.path());
        let start = Local.with_ymd_and_hms(2026, 12, 14, 18, 5, 0).unwrap();

        let first = folder.save_ride(start, "Sweet Spot: 3x10", b"one").unwrap();
        let second = folder.save_ride(start, "Sweet Spot: 3x10", b"two").unwrap();

        assert_eq!(
            first.file_name().unwrap().to_string_lossy(),
            "2026-12-14 1805 Sweet Spot- 3x10.fit"
        );
        assert_eq!(
            second.file_name().unwrap().to_string_lossy(),
            "2026-12-14 1805 Sweet Spot- 3x10 (2).fit"
        );
        assert_eq!(fs::read(&first).unwrap(), b"one");
        assert_eq!(fs::read(&second).unwrap(), b"two");
    }

    #[test]
    fn an_empty_title_still_gives_a_name() {
        assert_eq!(safe_file_stem(" ... ", "Ride"), "Ride");
        assert_eq!(safe_file_stem("a/b\\c", "Ride"), "a-b-c");
    }

    #[test]
    fn workout_files_are_listed_from_subfolders_but_not_originals_or_garmin_raw() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = open(dir.path());
        let workouts = folder.workouts_dir();
        for sub in ["trainerroad", "originals", "garmin/raw"] {
            fs::create_dir_all(workouts.join(sub)).unwrap();
        }
        for file in [
            "b.txt",
            "trainerroad/A.MRC",
            "trainerroad/c.erg",
            "d.fit",
            "e.zwo",
            "notes.pdf",
            ".hidden.txt",
            "originals/b.mrc",
            "garmin/raw/1.txt",
        ] {
            fs::write(workouts.join(file), "x").unwrap();
        }

        let list = folder.list_workouts().unwrap();
        let names: Vec<&str> = list.iter().map(|w| w.relative.as_str()).collect();
        assert_eq!(
            names,
            [
                "b.txt",
                "d.fit",
                "e.zwo",
                "trainerroad/A.MRC",
                "trainerroad/c.erg"
            ]
        );
        assert_eq!(folder.read_workout(&list[0]).unwrap(), b"x");
        assert_eq!(list[3].name(), "A");
    }
}
