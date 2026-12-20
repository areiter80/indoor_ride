//! What the app needs from the computer itself during a ride: keeping it and the display
//! awake, and playing the interval beeps. Only the app uses this; the ride logic stays
//! free of it.

pub mod beeper;
pub mod keep_awake;

pub use beeper::Beeper;
pub use keep_awake::KeepAwake;
