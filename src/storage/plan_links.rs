//! Which downloaded workout goes with which intervals.icu planned ride: `plan-links.json`
//! in the app-data folder, so a ride of the workout is linked to the plan even after the
//! app restarts. Kept on this computer like `uploads.json`: it only steers this
//! computer's uploads. Written whole each time, to a temporary file that's renamed over
//! it. A file that can't be read is treated as empty (the cost is one ride uploaded
//! without the link), and links older than `KEEP_DAYS` are dropped when one is added.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::safe_write::write_atomically;

/// The file's name in the app-data folder.
pub const PLAN_LINKS_FILE: &str = "plan-links.json";
/// How long a link is kept: a planned ride is ridden on its day or soon after.
const KEEP_DAYS: i64 = 14;

/// One downloaded workout and the planned ride it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanLink {
    /// The workout's path in the library, relative to `workouts/`.
    pub workout: String,
    /// The intervals.icu event.
    pub event_id: i64,
    /// The day it was downloaded.
    pub saved_on: NaiveDate,
}

/// The links this computer knows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanLinks {
    links: Vec<PlanLink>,
}

/// The file at `app_data`.
pub fn plan_links_path(app_data: &Path) -> PathBuf {
    app_data.join(PLAN_LINKS_FILE)
}

impl PlanLinks {
    /// Read the file. A missing file has no links; one that can't be read is logged and
    /// treated the same.
    pub fn load(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(e) => {
                tracing::warn!("Couldn't read {}: {e}", path.display());
                return Self::default();
            }
        };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("Couldn't read {}: {e}", path.display());
            Self::default()
        })
    }

    /// Write the file.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        write_atomically(path, text.as_bytes())
    }

    /// Link `workout` to `event_id`, replacing any earlier link of either, and drop links
    /// saved more than `KEEP_DAYS` before `today`.
    pub fn insert(&mut self, workout: &str, event_id: i64, today: NaiveDate) {
        self.links.retain(|link| {
            link.workout != workout
                && link.event_id != event_id
                && (today - link.saved_on).num_days() <= KEEP_DAYS
        });
        self.links.push(PlanLink {
            workout: workout.to_string(),
            event_id,
            saved_on: today,
        });
    }

    /// The planned ride `workout` came from.
    pub fn event_for(&self, workout: &str) -> Option<i64> {
        self.links
            .iter()
            .find(|link| link.workout == workout)
            .map(|link| link.event_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    #[test]
    fn links_survive_a_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = plan_links_path(&dir.path().join("app"));
        let mut links = PlanLinks::default();
        links.insert("intervals.icu/2026-12-21 Sweet Spot.mrc", 42, day(21));
        links.save(&path).unwrap();

        let loaded = PlanLinks::load(&path);
        assert_eq!(
            loaded.event_for("intervals.icu/2026-12-21 Sweet Spot.mrc"),
            Some(42)
        );
        assert_eq!(loaded.event_for("other.mrc"), None);
    }

    #[test]
    fn a_missing_or_damaged_file_has_no_links() {
        let dir = tempfile::tempdir().unwrap();
        let path = plan_links_path(dir.path());
        assert_eq!(PlanLinks::load(&path), PlanLinks::default());
        fs::write(&path, "not json").unwrap();
        assert_eq!(PlanLinks::load(&path), PlanLinks::default());
    }

    #[test]
    fn a_new_link_replaces_one_for_the_same_workout_or_event() {
        let mut links = PlanLinks::default();
        links.insert("a.mrc", 1, day(21));
        links.insert("a.mrc", 2, day(21));
        assert_eq!(links.event_for("a.mrc"), Some(2));
        links.insert("b.mrc", 2, day(21));
        assert_eq!(links.event_for("a.mrc"), None);
        assert_eq!(links.event_for("b.mrc"), Some(2));
    }

    #[test]
    fn old_links_are_dropped_when_one_is_added() {
        let mut links = PlanLinks::default();
        links.insert("old.mrc", 1, day(1));
        links.insert("recent.mrc", 2, day(10));
        links.insert("today.mrc", 3, day(21));
        assert_eq!(links.event_for("old.mrc"), None);
        assert_eq!(links.event_for("recent.mrc"), Some(2));
        assert_eq!(links.event_for("today.mrc"), Some(3));
    }
}
