//! The workouts in the data folder's `workouts/`, read and parsed.
//!
//! A file that can't be read or parsed is listed with its error rather than left out, so
//! the rider sees why a workout is missing.

use crate::workouts::course::read_course;
use crate::workouts::types::Workout;

use super::data_folder::{DataFolder, DataFolderError};

/// One workout file and what became of it.
#[derive(Debug, Clone)]
pub struct LoadedWorkout {
    /// Path relative to `workouts/`, for display.
    pub relative: String,
    pub workout: Result<Workout, String>,
}

/// Read and parse every workout file. An error only if `workouts/` can't be listed.
pub fn load_workouts(folder: &DataFolder) -> Result<Vec<LoadedWorkout>, DataFolderError> {
    let files = folder.list_workouts()?;
    Ok(files
        .into_iter()
        .map(|file| {
            let workout = folder
                .read_workout(&file)
                .map_err(|e| e.to_string())
                .and_then(|text| {
                    read_course(&text, &file.name(), None)
                        .map(|imported| imported.workout)
                        .map_err(|e| e.to_string())
                });
            if let Err(e) = &workout {
                tracing::warn!("Workout {} can't be used: {e}", file.relative);
            }
            LoadedWorkout {
                relative: file.relative,
                workout,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::settings::Settings;
    use std::fs;

    const GOOD: &str = "[COURSE HEADER]
VERSION = 2
UNITS = ENGLISH
DESCRIPTION = Test
FILE NAME = Sweet spot
MINUTES PERCENT
[END COURSE HEADER]
[COURSE DATA]
0.00\t50
5.00\t50
5.00\t90
15.00\t90
[END COURSE DATA]
";

    #[test]
    fn good_files_parse_and_broken_ones_say_why() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = DataFolder::open(dir.path(), Settings::default).unwrap();
        fs::write(folder.workouts_dir().join("sweet spot.mrc"), GOOD).unwrap();
        fs::write(folder.workouts_dir().join("broken.mrc"), "not a workout").unwrap();

        let loaded = load_workouts(&folder).unwrap();

        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].relative, "broken.mrc");
        assert!(loaded[0].workout.is_err());
        assert_eq!(loaded[1].relative, "sweet spot.mrc");
        let workout = loaded[1].workout.as_ref().unwrap();
        assert_eq!(workout.seconds(), 15 * 60);
        assert_eq!(
            workout.name, "sweet spot",
            "the file name is the workout's name"
        );
    }

    #[test]
    fn an_empty_folder_has_no_workouts() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = DataFolder::open(dir.path(), Settings::default).unwrap();
        assert!(load_workouts(&folder).unwrap().is_empty());
    }
}
