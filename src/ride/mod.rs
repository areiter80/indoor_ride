//! Running a ride: the ride controller, what it reports to the screen, and the driver
//! task that ticks it.

pub mod controller;
pub mod driver;

pub use controller::{
    FinishedRide, Measurement, RideController, RideError, RideMessage, RidePhase, RideSettings,
    RideView, WorkoutProgress,
};
pub use driver::{RideHandle, RideRequest};
