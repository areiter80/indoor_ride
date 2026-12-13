//! Recording module for ride data capture and export.
pub mod exporter_fit;
pub mod recorder;
pub mod types;

pub use exporter_fit::{
    export_fit, export_fit_to_file, export_fit_with_laps, export_fit_with_segments,
    export_fit_with_workout, extract_workout_segment_durations, generate_fit_filename, LapData,
};
pub use recorder::{LapMarker, RecoverableRide, RideRecorder, StorageStatus};
pub use types::{
    ExportConfig, ExportError, ExportFormat, LiveRideSummary, RecorderConfig, RecorderError,
    RecordingStatus, Ride, RideSample,
};
