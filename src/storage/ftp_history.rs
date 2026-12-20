//! `ftp-history.csv` in the data folder: one row each time the rider's FTP changes.
//!
//! ```text
//! date,ftp_watts,source
//! 2026-12-16,250,settings
//! 2027-01-10,258,intervals.icu eFTP
//! ```
//!
//! The file is plain text the rider can open in a spreadsheet. It's rewritten whole
//! through `write_atomically` with the new row added.

use std::fs;
use std::io;
use std::path::PathBuf;

use chrono::NaiveDate;

use super::data_folder::{DataFolder, DataFolderError};
use super::safe_write::write_atomically;

/// The history file at the top of the data folder.
pub const FTP_HISTORY_FILE: &str = "ftp-history.csv";

const HEADER: &str = "date,ftp_watts,source";

/// Where a new FTP came from.
pub mod source {
    /// Changed on the Settings screen (or in `settings.toml`, noticed at start).
    pub const SETTINGS: &str = "settings";
    /// The rider accepted intervals.icu's eFTP.
    pub const INTERVALS_EFTP: &str = "intervals.icu eFTP";
}

/// One change of FTP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FtpChange {
    pub date: NaiveDate,
    pub ftp_watts: u16,
    pub source: String,
}

/// Read the history file's text. A line that can't be read is an error naming its line.
pub fn parse_history(text: &str) -> Result<Vec<FtpChange>, String> {
    let mut changes = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let line = line.trim();
        if line.is_empty() || (number == 1 && line == HEADER) {
            continue;
        }
        let mut parts = line.splitn(3, ',');
        let (Some(date), Some(watts)) = (parts.next(), parts.next()) else {
            return Err(format!("line {number}: expected date,ftp_watts,source"));
        };
        let date = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d")
            .map_err(|_| format!("line {number}: \"{}\" isn't a date", date.trim()))?;
        let ftp_watts = watts
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|w| *w > 0)
            .ok_or_else(|| format!("line {number}: \"{}\" isn't an FTP in watts", watts.trim()))?;
        let source = parts.next().unwrap_or("").trim().to_string();
        changes.push(FtpChange {
            date,
            ftp_watts,
            source,
        });
    }
    Ok(changes)
}

/// The history as file text.
pub fn history_text(changes: &[FtpChange]) -> String {
    let mut text = String::from(HEADER);
    text.push('\n');
    for change in changes {
        let source: String = change
            .source
            .chars()
            .filter(|c| *c != '\n' && *c != '\r')
            .collect();
        text.push_str(&format!(
            "{},{},{}\n",
            change.date.format("%Y-%m-%d"),
            change.ftp_watts,
            source
        ));
    }
    text
}

impl DataFolder {
    fn ftp_history_path(&self) -> PathBuf {
        self.root().join(FTP_HISTORY_FILE)
    }

    /// The FTP history, oldest first; empty if there's no file yet.
    pub fn ftp_history(&self) -> Result<Vec<FtpChange>, DataFolderError> {
        let path = self.ftp_history_path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => {
                return Err(DataFolderError::Io {
                    action: "Could not read",
                    path,
                    source,
                })
            }
        };
        parse_history(&text).map_err(|why| DataFolderError::Io {
            action: "Could not read",
            path,
            source: io::Error::new(io::ErrorKind::InvalidData, why),
        })
    }

    /// Add a row for a new FTP, unless it's the FTP the history already ends with.
    /// Returns whether a row was added.
    pub fn record_ftp(
        &self,
        date: NaiveDate,
        ftp_watts: u16,
        source: &str,
    ) -> Result<bool, DataFolderError> {
        let mut changes = self.ftp_history()?;
        if changes
            .last()
            .is_some_and(|last| last.ftp_watts == ftp_watts)
        {
            return Ok(false);
        }
        changes.push(FtpChange {
            date,
            ftp_watts,
            source: source.to_string(),
        });
        let path = self.ftp_history_path();
        write_atomically(&path, history_text(&changes).as_bytes()).map_err(|source| {
            DataFolderError::Io {
                action: "Could not write",
                path,
                source,
            }
        })?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::settings::Settings;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    #[test]
    fn changes_are_added_once_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = DataFolder::open(dir.path(), Settings::default).unwrap();
        assert!(folder.ftp_history().unwrap().is_empty());

        assert!(folder.record_ftp(day(1), 250, source::SETTINGS).unwrap());
        assert!(!folder.record_ftp(day(2), 250, source::SETTINGS).unwrap());
        assert!(folder
            .record_ftp(day(16), 258, source::INTERVALS_EFTP)
            .unwrap());

        let text = fs::read_to_string(dir.path().join(FTP_HISTORY_FILE)).unwrap();
        assert_eq!(
            text,
            "date,ftp_watts,source\n2026-12-01,250,settings\n2026-12-16,258,intervals.icu eFTP\n"
        );
        let history = folder.ftp_history().unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[1].ftp_watts, 258);
        assert_eq!(history[1].source, "intervals.icu eFTP");
    }

    #[test]
    fn a_bad_line_is_an_error_with_its_number() {
        assert_eq!(
            parse_history("date,ftp_watts,source\n2026-12-01,250,settings\n2026-13-01,251,x\n"),
            Err("line 3: \"2026-13-01\" isn't a date".to_string())
        );
        assert_eq!(
            parse_history("2026-12-01,two fifty,settings\n"),
            Err("line 1: \"two fifty\" isn't an FTP in watts".to_string())
        );
        assert!(parse_history("2026-12-01\n").is_err());
        // Hand-edited: no header, no source, a blank line.
        assert_eq!(
            parse_history("2026-12-01,250\n\n").unwrap()[0],
            FtpChange {
                date: day(1),
                ftp_watts: 250,
                source: String::new()
            }
        );
    }

    #[test]
    fn an_unreadable_file_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = DataFolder::open(dir.path(), Settings::default).unwrap();
        let path = dir.path().join(FTP_HISTORY_FILE);
        fs::write(&path, "not,a history\n").unwrap();
        assert!(folder.record_ftp(day(1), 250, source::SETTINGS).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "not,a history\n");
    }
}
