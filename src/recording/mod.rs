//! Recording module for ride data capture and export.
pub mod exporter_fit;
pub mod recorder;
pub mod types;

pub use exporter_fit::{
    export_fit, export_fit_with_laps, export_fit_with_segments, export_fit_with_workout,
    export_ride_fit, extract_workout_segment_durations, LapData,
};
pub use recorder::{LapMarker, RecoverableRide, RideRecorder, StorageStatus};
pub use types::{
    seconds_since_start, ClockStop, ExportConfig, ExportError, ExportFormat, LiveRideSummary,
    RecorderConfig, RecorderError, RecordingStatus, Ride, RideSample,
};
