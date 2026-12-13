//! Workout module for structured training sessions.

pub mod engine;
pub mod exporter_mrc;
pub mod parser_mrc;
pub mod types;

pub use engine::WorkoutEngine;
pub use exporter_mrc::{
    export_mrc, export_mrc_to_file, export_mrc_with_ftp, generate_mrc_filename,
};
pub use parser_mrc::{parse_mrc, parse_mrc_file};
pub use types::{
    CadenceTarget, PowerTarget, SegmentProgress, SegmentType, Workout, WorkoutError, WorkoutEvent,
    WorkoutExportError, WorkoutFormat, WorkoutParseError, WorkoutSegment, WorkoutState,
    WorkoutStatus,
};
