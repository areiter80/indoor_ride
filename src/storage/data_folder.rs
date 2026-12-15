//! The data folder the rider chose: `settings.toml`, `workouts/` and `rides/`.
//!
//! Plain files here are the source of truth. Every write goes through
//! `safe_write::write_atomically`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};
use thiserror::Error;

use super::safe_write::write_atomically;
use super::settings::{Settings, SettingsError};

/// The settings file at the top of the data folder.
pub const SETTINGS_FILE: &str = "settings.toml";
/// Where workouts live (subfolders allowed).
pub const WORKOUTS_DIR: &str = "workouts";
/// Where finished rides are saved as `.fit` files.
pub const RIDES_DIR: &str = "rides";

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
            safe_file_stem(title)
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

    /// Every `.mrc` file under `workouts/`, sorted by relative path.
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
                if path.is_dir() {
                    pending.push(path);
                } else if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("mrc"))
                {
                    let relative = path
                        .strip_prefix(&root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    found.push(WorkoutFile { path, relative });
                }
            }
        }
        found.sort_by_key(|w| w.relative.to_lowercase());
        Ok(found)
    }

    /// Read a workout file as text.
    pub fn read_workout(&self, file: &WorkoutFile) -> Result<String, DataFolderError> {
        fs::read_to_string(&file.path).map_err(|source| DataFolderError::Io {
            action: "Could not read",
            path: file.path.clone(),
            source,
        })
    }
}

/// A title made safe for a file name on Windows and macOS.
fn safe_file_stem(title: &str) -> String {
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
        "Ride".to_string()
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
        assert_eq!(safe_file_stem(" ... "), "Ride");
        assert_eq!(safe_file_stem("a/b\\c"), "a-b-c");
    }

    #[test]
    fn workouts_are_listed_from_subfolders() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = open(dir.path());
        let workouts = folder.workouts_dir();
        fs::create_dir_all(workouts.join("trainerroad")).unwrap();
        fs::write(workouts.join("b.mrc"), "x").unwrap();
        fs::write(workouts.join("trainerroad").join("A.MRC"), "x").unwrap();
        fs::write(workouts.join("notes.txt"), "x").unwrap();
        fs::write(workouts.join(".hidden.mrc"), "x").unwrap();

        let list = folder.list_workouts().unwrap();
        let names: Vec<&str> = list.iter().map(|w| w.relative.as_str()).collect();
        assert_eq!(names, ["b.mrc", "trainerroad/A.MRC"]);
        assert_eq!(folder.read_workout(&list[0]).unwrap(), "x");
    }
}
