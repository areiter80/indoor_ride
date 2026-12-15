//! UI screens for the application.
pub mod data_folder;
pub mod home;
pub mod ride;
pub mod ride_detail;
pub mod ride_history;
pub mod ride_setup;
pub mod ride_summary;
pub mod sensor_setup;
pub mod settings;
pub mod workout_library;

pub use crate::recording::types::ExportFormat;
pub use data_folder::{DataFolderAction, DataFolderScreen};
pub use home::HomeScreen;
pub use ride::{RideAction, RideScreen, SaveStatus};
pub use ride_detail::{RideDetailAction, RideDetailScreen};
pub use ride_history::{
    DateFilter, RideHistoryAction, RideHistoryScreen, RideSyncStatus, SortOrder,
};
pub use ride_setup::{RideSetupAction, RideSetupScreen};
pub use ride_summary::{RideSummaryAction, RideSummaryScreen};
pub use sensor_setup::{SensorSetupAction, SensorSetupScreen};
pub use settings::{SettingsAction, SettingsScreen};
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
    /// Ride detail screen
    RideDetail,
    /// Settings screen
    Settings,
    /// Choosing what to ride
    RideSetup,
    /// Choosing the data folder (first start)
    DataFolder,
}
