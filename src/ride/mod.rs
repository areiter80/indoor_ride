//! Running a ride: the ride controller and what it reports to the screen.

pub mod controller;

pub use controller::{
    FinishedRide, Measurement, RideController, RideError, RideMessage, RidePhase, RideSettings,
    RideView, WorkoutProgress,
};
