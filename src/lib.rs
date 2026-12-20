//! Personal indoor-trainer app for a Wahoo KICKR, forked from RustRide.
//!
//! Bluetooth FTMS sensors, structured workouts in ERG mode, live metrics and ride
//! recording.

pub mod ai;
pub mod gearing;
pub mod metrics;
pub mod platform;
pub mod recording;
pub mod ride;
pub mod secrets;
pub mod sensors;
pub mod storage;
pub mod sync;
pub mod trainer;
pub mod ui;
pub mod workouts;

pub use metrics::calculator::MetricsCalculator;
pub use recording::recorder::RideRecorder;
pub use sensors::manager::SensorManager;
pub use storage::config::UserProfile;
pub use workouts::engine::WorkoutEngine;
