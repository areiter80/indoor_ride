//! UI screens for the application.
pub mod builder;
pub mod data_folder;
pub mod home;
pub mod planner;
pub mod ride;
pub mod ride_history;
pub mod ride_setup;
pub mod ride_summary;
pub mod sensor_setup;
pub mod settings;
pub mod uploads;
pub mod workout_library;

pub use crate::recording::types::ExportFormat;
pub use builder::{BuilderAction, BuilderScreen};
pub use data_folder::{DataFolderAction, DataFolderScreen};
pub use home::{FtpBanner, HomeAction, HomeScreen};
pub use planner::{PlanEntry, PlannerAction, PlannerScreen};
pub use ride::{Debrief, LiveChart, PlanReview, RideAction, RideScreen, SaveStatus};
pub use ride_history::{RideHistoryAction, RideHistoryScreen};
pub use ride_setup::{RideSetupAction, RideSetupScreen};
pub use ride_summary::{RideSummaryAction, RideSummaryScreen};
pub use sensor_setup::{SensorSetupAction, SensorSetupScreen};
pub use settings::{KeyJob, KeyPanel, SettingsAction, SettingsScreen};
pub use uploads::{UploadsAction, UploadsJob, UploadsScreen};
pub use workout_library::{ImportStatus, LibraryAction, WorkoutLibraryScreen};

/// Screen navigation state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screen {
    /// Home screen
    #[default]
    Home,
    /// Sensor setup screen
    SensorSetup,
    /// Workout library screen
    WorkoutLibrary,
    /// Active ride screen
    Ride,
    /// Ride summary screen
    RideSummary,
    /// Ride history screen
    RideHistory,
    /// Settings screen
    Settings,
    /// Choosing what to ride
    RideSetup,
    /// Choosing the data folder (first start)
    DataFolder,
    /// Writing or editing a workout
    Builder,
    /// intervals.icu and Strava
    Uploads,
    /// Planning a week of workouts
    Planner,
}
