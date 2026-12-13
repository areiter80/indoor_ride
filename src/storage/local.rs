//! Settings that stay on this computer (`local.toml` in the OS app-data folder): where
//! the data folder is. Never synced.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::safe_write::write_atomically;

/// The file name in the app-data folder.
pub const LOCAL_FILE: &str = "local.toml";

/// What this computer remembers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalConfig {
    /// The data folder the rider chose, if any.
    pub data_folder: Option<PathBuf>,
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
        };
        config.save(&path).unwrap();
        assert_eq!(LocalConfig::load(&path), config);
    }

    #[test]
    fn a_garbled_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(LOCAL_FILE);
        fs::write(&path, "data_folder = [").unwrap();
        assert_eq!(LocalConfig::load(&path), LocalConfig::default());
    }
}
