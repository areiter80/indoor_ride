//! The ride history: every `.fit` in the data folder's `rides/`, with its totals.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::NaiveDateTime;

use crate::recording::fit_summary::{summary_from_fit, RideSummary};

use super::data_folder::{DataFolder, DataFolderError};

/// One ride file.
#[derive(Debug, Clone, PartialEq)]
pub struct RideEntry {
    pub path: PathBuf,
    /// The file name without `.fit`.
    pub name: String,
    /// The ride's title: the name without the date and time it starts with.
    pub title: String,
    /// Its totals, or why they can't be read.
    pub summary: Result<RideSummary, String>,
}

/// Every ride in `rides/`, newest first. A file that can't be read is listed with the
/// reason, not left out.
pub fn load_ride_history(folder: &DataFolder) -> Result<Vec<RideEntry>, DataFolderError> {
    let dir = folder.rides_dir();
    let listing = fs::read_dir(&dir).map_err(|source| DataFolderError::Io {
        action: "Could not list",
        path: dir.clone(),
        source,
    })?;
    let mut entries: Vec<RideEntry> = listing
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_ride_file(path))
        .map(|path| load_ride(&path))
        .collect();
    // Newest first: by start time, then by name (which starts with the date).
    entries.sort_by(|a, b| {
        let started = |e: &RideEntry| e.summary.as_ref().ok().and_then(|s| s.started_at);
        started(b)
            .cmp(&started(a))
            .then_with(|| b.name.cmp(&a.name))
    });
    Ok(entries)
}

/// One ride file and its totals.
pub fn load_ride(path: &Path) -> RideEntry {
    let name = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_default();
    let summary = fs::read(path)
        .map_err(|e| format!("could not be read: {e}"))
        .and_then(|bytes| summary_from_fit(&bytes));
    RideEntry {
        path: path.to_path_buf(),
        title: title_of(&name),
        name,
        summary,
    }
}

fn is_ride_file(path: &Path) -> bool {
    let hidden = path
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'));
    let fit = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("fit"));
    fit && !hidden
}

impl RideEntry {
    /// When the ride started, from its file name ("2026-12-14 1800 …"), for a file whose
    /// own start time can't be read.
    pub fn named_start(&self) -> Option<NaiveDateTime> {
        dated(&self.name)
            .then(|| NaiveDateTime::parse_from_str(&self.name[..15], "%Y-%m-%d %H%M").ok())
            .flatten()
    }
}

/// Whether a name starts with the date and time the app names rides with.
fn dated(name: &str) -> bool {
    name.len() > 16
        && name.is_char_boundary(16)
        && name[..16].chars().enumerate().all(|(i, c)| match i {
            4 | 7 => c == '-',
            10 | 15 => c == ' ',
            _ => c.is_ascii_digit(),
        })
}

/// "2026-12-14 1800 Sweet spot (2)" is "Sweet spot (2)"; a name in another form is its
/// own title.
fn title_of(name: &str) -> String {
    if dated(name) {
        name[16..].to_string()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::types::{Ride, RideSample};
    use crate::storage::ride_files::save_ride_file;
    use crate::storage::settings::Settings;
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    fn save(folder: &DataFolder, hour: u32, title: &str, watts: u16) -> PathBuf {
        let started = Utc.with_ymd_and_hms(2026, 12, 14, hour, 0, 0).unwrap();
        let mut ride = Ride::new(Uuid::nil(), 200, started);
        ride.ended_at = Some(started + chrono::Duration::seconds(60));
        ride.duration_seconds = 60;
        ride.avg_power = Some(watts);
        ride.normalized_power = Some(watts);
        let samples: Vec<RideSample> = (0..60)
            .map(|s| {
                let mut sample = RideSample::new(s);
                sample.power_watts = Some(watts);
                sample
            })
            .collect();
        save_ride_file(folder, &ride, &samples, &[], &[], title)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn rides_are_listed_newest_first_with_their_totals() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = DataFolder::open(dir.path(), Settings::default).unwrap();
        save(&folder, 7, "Morning", 150);
        save(&folder, 18, "Evening", 210);
        save(&folder, 18, "Evening", 220);
        fs::write(folder.rides_dir().join("notes.txt"), "not a ride").unwrap();
        fs::write(folder.rides_dir().join(".hidden.fit"), "skip me").unwrap();
        fs::create_dir(folder.rides_dir().join("old.fit")).unwrap();

        let rides = load_ride_history(&folder).unwrap();
        let titles: Vec<&str> = rides.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["Evening (2)", "Evening", "Morning"]);
        let summary = rides[0].summary.as_ref().unwrap();
        assert_eq!(summary.avg_power, Some(220));
        assert_eq!(summary.timer_seconds, 60);
        assert_eq!(summary.ftp_watts, Some(200));
        assert!(rides[2].name.ends_with(" Morning"));
    }

    #[test]
    fn a_file_that_does_not_read_is_listed_with_the_reason() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = DataFolder::open(dir.path(), Settings::default).unwrap();
        save(&folder, 7, "Good", 150);
        fs::write(folder.rides_dir().join("Broken.FIT"), b"garbage").unwrap();

        let rides = load_ride_history(&folder).unwrap();
        assert_eq!(rides.len(), 2);
        let broken = rides.iter().find(|r| r.title == "Broken").unwrap();
        assert!(broken.summary.as_ref().unwrap_err().contains(".fit"));
    }

    #[test]
    fn an_empty_rides_folder_has_no_rides() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = DataFolder::open(dir.path(), Settings::default).unwrap();
        assert!(load_ride_history(&folder).unwrap().is_empty());
    }

    #[test]
    fn titles_drop_the_date_and_time_the_name_starts_with() {
        assert_eq!(title_of("2026-12-14 1800 Sweet spot"), "Sweet spot");
        assert_eq!(title_of("2026-12-14 1800 ERG 150 W (3)"), "ERG 150 W (3)");
        assert_eq!(title_of("Garmin ride"), "Garmin ride");
        assert_eq!(title_of("2026-12-14 1800"), "2026-12-14 1800");
        assert_eq!(title_of("2026-12-14T1800 x"), "2026-12-14T1800 x");
        assert_eq!(title_of("2026-12-14 1800 ünïcode"), "ünïcode");
    }

    #[test]
    fn a_ride_is_dated_from_its_name_when_its_file_says_nothing() {
        let entry = |name: &str| RideEntry {
            path: PathBuf::from(format!("{name}.fit")),
            name: name.into(),
            title: title_of(name),
            summary: Err("not a readable .fit".into()),
        };
        let start = entry("2026-12-14 1805 Sweet spot").named_start().unwrap();
        assert_eq!(
            start.format("%Y-%m-%d %H:%M").to_string(),
            "2026-12-14 18:05"
        );
        assert_eq!(entry("Garmin ride").named_start(), None);
        assert_eq!(entry("2026-13-40 2599 Bad date").named_start(), None);
    }
}
