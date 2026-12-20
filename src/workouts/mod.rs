//! Workouts: the model every format converts to and from, the format codecs, the power
//! limit check, library search, rescaling, and the engine that rides a workout second by
//! second.

pub mod course;
pub mod draft;
pub mod engine;
pub mod fit_workout;
pub mod import;
pub mod limits;
pub mod rescale;
pub mod search;
pub mod shorthand;
pub mod types;

pub use engine::WorkoutEngine;
pub use types::{
    Block, Cadence, Length, Power, PowerRange, ReadError, Step, Target, Workout, WorkoutError,
};
