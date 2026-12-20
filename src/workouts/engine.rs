//! Rides a workout: which step the rider is on, how far into it, and what ERG should
//! hold, one second at a time.
//!
//! The engine has no clock of its own: the ride controller calls `tick` once for every
//! second ridden. A lap step lasts until the rider skips it.

use crate::workouts::types::{Length, Step, Target, Workout, WorkoutError};

/// When the step changes, ERG moves to the new target over this many seconds, taking the
/// first move on the change itself: 100 W to 200 W gives 133, 167, 200.
const SMOOTHING_SECONDS: u32 = 3;

/// Where the engine is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineStatus {
    /// Loaded, not started.
    Ready,
    Running,
    /// The clock is stopped: the rider paused, or the trainer's link is gone.
    Paused,
    /// Every step has been ridden.
    Complete,
}

/// Something the ride controller should know about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkoutEvent {
    /// The last step ended.
    Completed,
}

/// Where the rider is in the workout.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// The step being ridden, counted from 0 in riding order (repeats expanded); the step
    /// count once the workout is complete.
    pub step_index: usize,
    /// How many steps are ridden, repeats expanded.
    pub steps: usize,
    pub step_elapsed_seconds: u32,
    /// None for a lap step.
    pub step_remaining_seconds: Option<u32>,
    /// What's left of this step and the fixed-length steps after it. Lap steps add none.
    pub remaining_seconds: u32,
    /// Seconds ridden in the workout so far.
    pub elapsed_seconds: u32,
    pub complete: bool,
}

/// Rides one workout.
#[derive(Debug, Clone)]
pub struct WorkoutEngine {
    steps: Vec<Step>,
    ftp: u16,
    status: EngineStatus,
    index: usize,
    in_step: u32,
    elapsed: u32,
    /// What ERG held just before the step changed, to smooth from.
    smooth_from: Option<f64>,
    events: Vec<WorkoutEvent>,
}

impl WorkoutEngine {
    /// An engine for `workout` at `ftp_watts`. Fails if the workout can't be ridden.
    pub fn new(workout: &Workout, ftp_watts: u16) -> Result<Self, WorkoutError> {
        workout.check()?;
        Ok(Self {
            steps: workout.steps().cloned().collect(),
            ftp: ftp_watts,
            status: EngineStatus::Ready,
            index: 0,
            in_step: 0,
            elapsed: 0,
            smooth_from: None,
            events: Vec::new(),
        })
    }

    pub fn status(&self) -> EngineStatus {
        self.status
    }

    pub fn is_complete(&self) -> bool {
        self.status == EngineStatus::Complete
    }

    /// Start at the first step. Does nothing once started.
    pub fn start(&mut self) {
        if self.status == EngineStatus::Ready {
            self.status = EngineStatus::Running;
        }
    }

    /// Stop the clock. Does nothing unless running.
    pub fn pause(&mut self) {
        if self.status == EngineStatus::Running {
            self.status = EngineStatus::Paused;
        }
    }

    /// Start the clock again. Does nothing unless paused.
    pub fn resume(&mut self) {
        if self.status == EngineStatus::Paused {
            self.status = EngineStatus::Running;
        }
    }

    /// One second ridden. Does nothing unless running.
    pub fn tick(&mut self) {
        if self.status != EngineStatus::Running {
            return;
        }
        self.elapsed += 1;
        self.in_step += 1;
        if let Some(Length::Seconds(seconds)) = self.step().map(|s| s.length) {
            if self.in_step >= seconds {
                self.next_step();
            }
        }
    }

    /// Move on to the next step, e.g. to end a lap step. Works while running or paused.
    pub fn skip(&mut self) -> Result<(), WorkoutError> {
        match self.status {
            EngineStatus::Running | EngineStatus::Paused => {
                self.next_step();
                Ok(())
            }
            EngineStatus::Ready => Err(WorkoutError::new(None, "the workout hasn't started")),
            EngineStatus::Complete => Err(WorkoutError::new(None, "the workout is complete")),
        }
    }

    /// The step being ridden; None once complete.
    pub fn step(&self) -> Option<&Step> {
        if self.is_complete() {
            None
        } else {
            self.steps.get(self.index)
        }
    }

    /// The step after the one being ridden, if any.
    pub fn upcoming_step(&self) -> Option<&Step> {
        if self.is_complete() {
            None
        } else {
            self.steps.get(self.index + 1)
        }
    }

    /// The watts ERG should hold now. None before the start, once complete, and during a
    /// free-ride step.
    pub fn target_watts(&self) -> Option<u16> {
        if matches!(self.status, EngineStatus::Ready | EngineStatus::Complete) {
            return None;
        }
        let watts = self.step_watts()?;
        let smoothed = match self.smooth_from {
            Some(from) if self.in_step + 1 < SMOOTHING_SECONDS => {
                let share = f64::from(self.in_step + 1) / f64::from(SMOOTHING_SECONDS);
                from + (watts - from) * share
            }
            _ => watts,
        };
        Some(to_watts(smoothed))
    }

    /// Whether the step being ridden has no ERG target.
    pub fn in_free_ride(&self) -> bool {
        self.step().is_some_and(|s| s.target == Target::FreeRide)
    }

    pub fn progress(&self) -> Progress {
        let step = self.step();
        let step_remaining = step
            .and_then(Step::fixed_seconds)
            .map(|seconds| seconds.saturating_sub(self.in_step));
        let later: u32 = self
            .steps
            .iter()
            .skip(self.index + 1)
            .filter_map(Step::fixed_seconds)
            .sum();
        Progress {
            step_index: if self.is_complete() {
                self.steps.len()
            } else {
                self.index
            },
            steps: self.steps.len(),
            step_elapsed_seconds: if step.is_some() { self.in_step } else { 0 },
            step_remaining_seconds: step_remaining,
            remaining_seconds: if self.is_complete() {
                0
            } else {
                step_remaining.unwrap_or(0) + later
            },
            elapsed_seconds: self.elapsed,
            complete: self.is_complete(),
        }
    }

    /// The events since the last call.
    pub fn take_events(&mut self) -> Vec<WorkoutEvent> {
        std::mem::take(&mut self.events)
    }

    /// The current step's own target now, before smoothing; None for a free ride.
    fn step_watts(&self) -> Option<f64> {
        let step = self.step()?;
        let fraction = match step.length {
            Length::Seconds(seconds) => f64::from(self.in_step) / f64::from(seconds),
            Length::Lap => 0.0,
        };
        step.target.watts_at(self.ftp, fraction)
    }

    fn next_step(&mut self) {
        // Smooth from what ERG holds now; after a free ride there's nothing to smooth
        // from.
        self.smooth_from = self.target_watts().map(f64::from);
        self.index += 1;
        self.in_step = 0;
        if self.index >= self.steps.len() {
            self.status = EngineStatus::Complete;
            self.smooth_from = None;
            self.events.push(WorkoutEvent::Completed);
            tracing::info!("Workout complete");
        }
    }
}

fn to_watts(watts: f64) -> u16 {
    watts.round().clamp(0.0, f64::from(u16::MAX)) as u16
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
