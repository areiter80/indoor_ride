//! Settings that stay on this computer (`local.toml` in the OS app-data folder): where
//! the data folder is. Never synced.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::database::Database;
use super::safe_write::write_atomically;
use super::settings::Settings;

/// The file name in the app-data folder.
pub const LOCAL_FILE: &str = "local.toml";

/// The log of the last run in the app-data folder, replaced at every start, so what
/// happened on a ride can be looked into after the Terminal is closed.
pub const LOG_FILE: &str = "last-run.log";
/// The run before's log, so a restart after a problem doesn't lose it.
pub const PREVIOUS_LOG_FILE: &str = "previous-run.log";

/// Start a new log file in `app_data`, keeping the last one as `PREVIOUS_LOG_FILE`.
pub fn create_log_file(app_data: &Path) -> std::io::Result<fs::File> {
    fs::create_dir_all(app_data)?;
    let log = app_data.join(LOG_FILE);
    if log.exists() {
        // If it can't be kept, the new log still starts.
        let _ = fs::rename(&log, app_data.join(PREVIOUS_LOG_FILE));
    }
    fs::File::create(log)
}

/// The database in the app-data folder. Before the data folder existed it held the rider
/// profile.
pub const OLD_DATABASE_FILE: &str = "rustride.db";

/// What this computer remembers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalConfig {
    /// The data folder the rider chose, if any.
    pub data_folder: Option<PathBuf>,
    /// The intervals.icu eFTP (watts) the rider said "Not now" to, so it isn't suggested
    /// again until the estimate changes.
    pub declined_eftp_watts: Option<u16>,
}

/// Where the data folder goes unless the rider picks another: `Indoor Ride` in their
/// Documents folder (or home folder).
pub fn suggested_data_folder() -> PathBuf {
    let dirs = directories::UserDirs::new();
    let base = dirs
        .as_ref()
        .and_then(|d| d.document_dir().map(Path::to_path_buf))
        .or_else(|| dirs.as_ref().map(|d| d.home_dir().to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Indoor Ride")
}

/// Settings for a new `settings.toml`: the rider profile from the old database in
/// `app_data` if there is one, so an FTP set before the data folder existed carries
/// over; otherwise the defaults.
pub fn first_settings(app_data: &Path) -> Settings {
    let path = app_data.join(OLD_DATABASE_FILE);
    if !path.exists() {
        return Settings::default();
    }
    match Database::open(&path).and_then(|db| db.get_or_create_default_user()) {
        Ok(profile) => {
            let mut settings = Settings::default();
            settings.apply_profile(&profile);
            match settings.validate() {
                Ok(()) => {
                    tracing::info!("Starting settings.toml from the old rider profile");
                    settings
                }
                Err(e) => {
                    tracing::warn!("Not using the old rider profile: {e}");
                    Settings::default()
                }
            }
        }
        Err(e) => {
            tracing::warn!("Could not read the old rider profile: {e}");
            Settings::default()
        }
    }
}

impl LocalConfig {
    /// Read `path`. A missing or unreadable file gives the defaults (the rider is asked
    /// for the data folder again), and says why in the log.
    pub fn load(path: &Path) -> LocalConfig {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return LocalConfig::default(),
            Err(e) => {
                tracing::warn!("Could not read {}: {e}", path.display());
                return LocalConfig::default();
            }
        };
        toml::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("Ignoring {}: {e}", path.display());
            LocalConfig::default()
        })
    }

    /// Write `path`, creating its folder if needed.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        write_atomically(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app").join(LOCAL_FILE);
        assert_eq!(LocalConfig::load(&path), LocalConfig::default());

        let config = LocalConfig {
            data_folder: Some(PathBuf::from("/Users/rider/Indoor Ride")),
            declined_eftp_watts: Some(258),
        };
        config.save(&path).unwrap();
        assert_eq!(LocalConfig::load(&path), config);
    }

    #[test]
    fn first_settings_carry_over_the_old_profile() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(first_settings(dir.path()), Settings::default());

        let db = Database::open(&dir.path().join(OLD_DATABASE_FILE)).unwrap();
        let mut profile = db.get_or_create_default_user().unwrap();
        profile.set_ftp(245).unwrap();
        profile.name = String::from("Rider");
        db.update_user(&profile).unwrap();
        drop(db);

        let settings = first_settings(dir.path());
        assert_eq!(settings.rider.ftp_watts, 245);
        assert_eq!(settings.rider.name, "Rider");
        assert_eq!(
            settings.power_limits,
            Settings::default().power_limits,
            "limits aren't in the old profile"
        );
    }

    #[test]
    fn each_start_begins_a_new_log_and_keeps_the_one_before() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let app_data = dir.path().join("app");

        create_log_file(&app_data)
            .unwrap()
            .write_all(b"first run")
            .unwrap();
        assert_eq!(fs::read(app_data.join(LOG_FILE)).unwrap(), b"first run");
        assert!(!app_data.join(PREVIOUS_LOG_FILE).exists());

        create_log_file(&app_data)
            .unwrap()
            .write_all(b"second run")
            .unwrap();
        assert_eq!(fs::read(app_data.join(LOG_FILE)).unwrap(), b"second run");
        assert_eq!(
            fs::read(app_data.join(PREVIOUS_LOG_FILE)).unwrap(),
            b"first run"
        );

        create_log_file(&app_data).unwrap();
        assert!(fs::read(app_data.join(LOG_FILE)).unwrap().is_empty());
        assert_eq!(
            fs::read(app_data.join(PREVIOUS_LOG_FILE)).unwrap(),
            b"second run"
        );
    }

    #[test]
    fn a_garbled_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(LOCAL_FILE);
        fs::write(&path, "data_folder = [").unwrap();
        assert_eq!(LocalConfig::load(&path), LocalConfig::default());
    }
}
