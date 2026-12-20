//! Running a ride: the ride controller, what it reports to the screen, and the driver
//! task that ticks it.

pub mod controller;
pub mod driver;
pub mod heart_rate;
pub mod plan;

pub use controller::{
    FinishedRide, GearRules, GearView, HeartRateView, Measurement, NextStep, RideController,
    RideError, RideMessage, RidePhase, RideSettings, RideSound, RideView, SpiralRules, TrainerHold,
    WorkoutProgress,
};
pub use driver::{RideHandle, RideRequest, SoundSink};

#[cfg(test)]
#[path = "end_to_end_tests.rs"]
mod end_to_end_tests;
