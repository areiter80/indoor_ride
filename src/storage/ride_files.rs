//! Saving a finished ride as a `.fit` file in the data folder's `rides/`.

use std::path::PathBuf;

use chrono::Local;
use thiserror::Error;

use crate::recording::exporter_fit::export_ride_fit;
use crate::recording::types::{ClockStop, ExportError, Ride, RideSample};
use crate::workouts::types::Workout;

use super::data_folder::{DataFolder, DataFolderError};

/// Why a ride wasn't saved.
#[derive(Debug, Error)]
pub enum RideFileError {
    #[error("the ride could not be turned into a .fit file: {0}")]
    Export(ExportError),
    #[error(transparent)]
    Write(#[from] DataFolderError),
}

/// Write the ride to `rides/`, named after its local start time and `title`, with the
/// workout's steps as laps, `clock_stops` as pauses, and this computer's time zone as the
/// file's local time.
/// Returns the file written, or None if there was nothing to save (the ride ended before
/// a second was recorded).
pub fn save_ride_file(
    folder: &DataFolder,
    ride: &Ride,
    samples: &[RideSample],
    clock_stops: &[ClockStop],
    title: &str,
    workout: Option<&Workout>,
) -> Result<Option<PathBuf>, RideFileError> {
    let started_at = ride.started_at.with_timezone(&Local);
    let utc_offset_seconds = started_at.offset().local_minus_utc();
    let bytes = match export_ride_fit(ride, samples, clock_stops, workout, utc_offset_seconds) {
        Ok(bytes) => bytes,
        Err(ExportError::NoData) => return Ok(None),
        Err(e) => return Err(RideFileError::Export(e)),
    };
    Ok(Some(folder.save_ride(started_at, title, &bytes)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::settings::Settings;
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    fn ride_with(seconds: u32) -> (Ride, Vec<RideSample>) {
        let ride = Ride::new(
            Uuid::nil(),
            200,
            Utc.with_ymd_and_hms(2026, 12, 1, 18, 30, 0).unwrap(),
        );
        let samples = (0..seconds)
            .map(|s| {
                let mut sample = RideSample::new(s);
                sample.power_watts = Some(150);
                sample.target_power = Some(150);
                sample
            })
            .collect();
        (ride, samples)
    }

    #[test]
    fn a_ride_is_saved_in_rides_as_a_fit_file_that_decodes() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = DataFolder::open(dir.path(), Settings::default).unwrap();
        let (ride, samples) = ride_with(30);

        let path = save_ride_file(&folder, &ride, &samples, &[], "ERG 150 W", None)
            .unwrap()
            .expect("a file");

        assert_eq!(path.parent().unwrap(), folder.rides_dir());
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.ends_with("ERG 150 W.fit"), "{name}");
        let mut file = std::fs::File::open(&path).unwrap();
        let records = fitparser::from_reader(&mut file).expect("the file decodes");
        let record_count = records
            .iter()
            .filter(|r| r.kind() == fitparser::profile::MesgNum::Record)
            .count();
        assert_eq!(record_count, 30);
    }

    #[test]
    fn a_ride_with_no_samples_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = DataFolder::open(dir.path(), Settings::default).unwrap();
        let (ride, samples) = ride_with(0);

        let saved = save_ride_file(&folder, &ride, &samples, &[], "Free ride", None).unwrap();

        assert_eq!(saved, None);
        assert_eq!(std::fs::read_dir(folder.rides_dir()).unwrap().count(), 0);
    }
}
