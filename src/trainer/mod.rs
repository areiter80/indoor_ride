//! Trainer control, without Bluetooth: the commands the app sends, the events it gets
//! back, the `Trainer` trait the ride controller talks to, the command filter every
//! Control Point write passes through, and a `FakeTrainer` for tests.
//!
//! The Bluetooth implementation lives in `crate::sensors::trainer`. This module doesn't
//! touch btleplug, egui, the file system or the clock: time comes in as an argument.

pub mod fake;
pub mod filter;

pub use fake::FakeTrainer;
pub use filter::{CommandFilter, ControlWrite, PowerLimits, TrainerRanges};

/// Where a power target came from. Targets the app makes up are capped at the steady max
/// as well as the ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetSource {
    /// A step of the workout being ridden.
    Workout,
    /// Made up by the app: an intensity offset, the reconnect ramp, the low target.
    Generated,
}

/// What the app asks the trainer to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrainerCommand {
    /// Take control of the trainer (FTMS Request Control).
    RequestControl,
    /// Start or resume the trainer's session (FTMS Start or Resume).
    Start,
    /// Hold this power in ERG mode (FTMS Set Target Power).
    SetTargetPower { watts: u16, source: TargetSource },
    /// Leave ERG for resistance mode at this share of the trainer's resistance range,
    /// 0 to 100 (FTMS Set Target Resistance Level). The rider's pedaling sets the power.
    SetResistance { percent: u8 },
    /// Leave ERG mode and give up control, so other apps can use the trainer (FTMS Reset).
    Reset,
}

/// What the trainer reports back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrainerEvent {
    /// The link was lost. Nothing can be sent until it comes back.
    LinkLost,
    /// The link is back. Control, the session and the target were lost with it.
    Reconnected,
    /// The trainer accepted a command.
    CommandDone(ControlWrite),
    /// A command failed. The rider must be told.
    CommandFailed { write: ControlWrite, error: String },
    /// The trainer took control away (another app, or the trainer reset itself).
    ControlLost,
}

/// The trainer as the ride controller sees it. Calls never block: commands are queued
/// and their outcome comes back from `poll_events`.
pub trait Trainer: Send {
    /// Queue a command.
    fn send(&mut self, command: TrainerCommand);

    /// Take the events that arrived since the last call, oldest first.
    fn poll_events(&mut self) -> Vec<TrainerEvent>;
}

impl<T: Trainer + ?Sized> Trainer for Box<T> {
    fn send(&mut self, command: TrainerCommand) {
        (**self).send(command);
    }

    fn poll_events(&mut self) -> Vec<TrainerEvent> {
        (**self).poll_events()
    }
}

/// The trainer of a free ride, which controls nothing: commands go nowhere and nothing
/// comes back. A free ride sends none anyway.
#[derive(Debug, Default)]
pub struct NoTrainer;

impl Trainer for NoTrainer {
    fn send(&mut self, command: TrainerCommand) {
        tracing::warn!("A free ride has no trainer to send {command:?} to");
    }

    fn poll_events(&mut self) -> Vec<TrainerEvent> {
        Vec::new()
    }
}
