//! The ride controller: runs a ride from start to end. It owns the workout engine, the
//! trainer and the recorder, ticks once a second, sends ERG targets when they change,
//! records a sample each second, and handles pause, resume, skip and end.
//!
//! It fails safe, never high:
//! - pause: a low target;
//! - end (also on app exit or an error): a low target, then Reset to release control;
//! - lost connection: nothing can be sent, so the workout clock stops and the rider is
//!   told;
//! - reconnect: Request Control, Start, the low target, then a ramp up to the workout's
//!   target (the Bluetooth layer re-enables Control Point indications first);
//! - the trainer takes control away: the workout pauses and the rider is told;
//! - a failed command: the rider is told, and a failed target is sent again.
//!
//! No egui, btleplug, file system or clock here: `now` is a monotonic time passed in by
//! the caller, and wall-clock times are passed in where the ride file needs them.

use std::time::Duration;

use chrono::{DateTime, Utc};
use thiserror::Error;
use uuid::Uuid;

use crate::recording::recorder::RideRecorder;
use crate::recording::types::{ClockStop, Ride, RideSample};
use crate::trainer::{ControlWrite, TargetSource, Trainer, TrainerCommand, TrainerEvent};
use crate::workouts::engine::WorkoutEngine;
use crate::workouts::types::{Workout, WorkoutEvent, WorkoutStatus};

/// A reading older than this isn't shown or recorded.
const STALE_AFTER: Duration = Duration::from_secs(3);

/// If the ticks stop for longer than this (the computer slept), the gap isn't counted as
/// ride time.
const MAX_CATCH_UP: Duration = Duration::from_secs(5);

/// How many messages the view keeps.
const MESSAGES_KEPT: usize = 4;

/// The settings a ride needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RideSettings {
    pub ftp_watts: u16,
    /// Sent on pause and end, and where the ramp starts after a reconnect.
    pub low_target_watts: u16,
    /// How long the ramp after a reconnect takes.
    pub reconnect_ramp_seconds: u32,
}

/// The latest values from the sensors. Each field is optional: the trainer gives power,
/// cadence and speed, the strap heart rate.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Measurement {
    pub power_watts: Option<u16>,
    pub cadence_rpm: Option<u8>,
    pub heart_rate_bpm: Option<u8>,
    pub speed_kmh: Option<f32>,
}

/// Where the ride is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RidePhase {
    /// Created, not started.
    Ready,
    Riding,
    Paused,
    /// The trainer's connection is gone; the clock is stopped.
    LinkLost,
    Ended,
}

/// A message for the rider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RideMessage {
    pub text: String,
    pub is_error: bool,
}

/// What a message is about, so a message about a problem goes once the problem is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum About {
    /// Stays until the rider dismisses it. A failed control write is one: the rider must
    /// see it.
    Note,
    /// The link is down: goes when the trainer reconnects.
    LinkLost,
    /// Another app took control: goes once the ride has it back.
    ControlLost,
}

#[derive(Debug, Clone)]
struct Said {
    message: RideMessage,
    about: About,
}

/// Where the workout is, for the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkoutProgress {
    pub name: String,
    /// 1-based
    pub step: usize,
    pub steps: usize,
    pub step_remaining_seconds: u32,
    pub step_target_watts: Option<u16>,
    pub remaining_seconds: u32,
    pub complete: bool,
}

/// What the screen shows.
#[derive(Debug, Clone, PartialEq)]
pub struct RideView {
    pub phase: RidePhase,
    /// Ride time so far (paused and disconnected time not counted).
    pub elapsed_seconds: u32,
    pub distance_meters: f64,
    /// Whether the trainer is in ERG under this ride's control.
    pub erg: bool,
    /// The last target sent to the trainer (before the trainer's own range clamp).
    pub target_watts: Option<u16>,
    /// Ramping back up after a reconnect.
    pub ramping: bool,
    pub workout: Option<WorkoutProgress>,
    /// Current readings (stale ones left out).
    pub current: Measurement,
    /// Newest last.
    pub messages: Vec<RideMessage>,
}

/// A finished ride, ready to export.
#[derive(Debug, Clone)]
pub struct FinishedRide {
    pub ride: Ride,
    pub samples: Vec<RideSample>,
    /// When the clock stood still (pauses, lost links), for the saved file's times.
    pub clock_stops: Vec<ClockStop>,
    /// The riding second of each lap's last sample: a lap per workout step as it was
    /// ridden (skips included), then one after the workout ended. Empty for one lap.
    pub lap_ends: Vec<u32>,
    /// The workout's name, or None for a free ride.
    pub workout_name: Option<String>,
}

/// What can go wrong when driving a ride.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RideError {
    #[error("the workout can't be ridden: {0}")]
    Workout(String),
    #[error("the ride is not in a state to {0}")]
    WrongPhase(&'static str),
}

/// Ramping back up to the workout's target after a reconnect.
#[derive(Debug, Clone, Copy)]
struct Ramp {
    from: u16,
    elapsed: u32,
    seconds: u32,
}

/// When each value of the latest measurement arrived.
#[derive(Debug, Clone, Copy, Default)]
struct Latest {
    power: Option<(u16, Duration)>,
    cadence: Option<(u8, Duration)>,
    heart_rate: Option<(u8, Duration)>,
    speed: Option<(f32, Duration)>,
}

/// Runs one ride.
pub struct RideController<T: Trainer> {
    trainer: T,
    engine: WorkoutEngine,
    recorder: RideRecorder,
    settings: RideSettings,
    workout_name: Option<String>,
    phase: RidePhase,
    /// The ride was paused when the link was lost.
    paused_before_link_lost: bool,
    /// The trainer took control away; Resume must request it again.
    control_lost: bool,
    /// When the ride started, on the clock passed to `tick`.
    started_now: Duration,
    last_second_at: Duration,
    elapsed_seconds: u32,
    /// Every time the clock stood still, and the seconds they add up to.
    clock_stops: Vec<ClockStop>,
    stopped_seconds: u32,
    /// The workout step being ridden (the step count once it's complete), and where each
    /// lap ended.
    step: Option<usize>,
    lap_ends: Vec<u32>,
    distance_meters: f64,
    energy_joules: f64,
    latest: Latest,
    /// The last target sent, as requested (the filter may clamp it).
    last_target: Option<u16>,
    ramp: Option<Ramp>,
    messages: Vec<Said>,
}

impl<T: Trainer> RideController<T> {
    /// A ride on `trainer`: ERG through `workout`, or a free ride without one.
    pub fn new(
        trainer: T,
        settings: RideSettings,
        workout: Option<Workout>,
    ) -> Result<Self, RideError> {
        let mut engine = WorkoutEngine::new();
        let workout_name = workout.as_ref().map(|w| w.name.clone());
        if let Some(workout) = workout {
            engine
                .load(workout, settings.ftp_watts)
                .map_err(|e| RideError::Workout(e.to_string()))?;
        }
        Ok(Self {
            trainer,
            engine,
            recorder: RideRecorder::with_defaults(),
            settings,
            workout_name,
            phase: RidePhase::Ready,
            paused_before_link_lost: false,
            control_lost: false,
            started_now: Duration::ZERO,
            last_second_at: Duration::ZERO,
            elapsed_seconds: 0,
            clock_stops: Vec::new(),
            stopped_seconds: 0,
            step: None,
            lap_ends: Vec::new(),
            distance_meters: 0.0,
            energy_joules: 0.0,
            latest: Latest::default(),
            last_target: None,
            ramp: None,
            messages: Vec::new(),
        })
    }

    /// Whether this ride controls the trainer in ERG.
    pub fn is_erg(&self) -> bool {
        self.engine.has_workout()
    }

    pub fn phase(&self) -> RidePhase {
        self.phase
    }

    /// The trainer, e.g. for tests.
    pub fn trainer(&self) -> &T {
        &self.trainer
    }

    pub fn trainer_mut(&mut self) -> &mut T {
        &mut self.trainer
    }

    /// Start riding: take control of the trainer and send the first target.
    pub fn start(&mut self, now: Duration, started_at: DateTime<Utc>) -> Result<(), RideError> {
        if self.phase != RidePhase::Ready {
            return Err(RideError::WrongPhase("start"));
        }
        self.recorder
            .start(Uuid::nil(), self.settings.ftp_watts, started_at)
            .map_err(|e| RideError::Workout(e.to_string()))?;
        if self.is_erg() {
            self.engine
                .start()
                .map_err(|e| RideError::Workout(e.to_string()))?;
            self.trainer.send(TrainerCommand::RequestControl);
            self.trainer.send(TrainerCommand::Start);
        }
        self.phase = RidePhase::Riding;
        self.started_now = now;
        self.last_second_at = now;
        self.step = self.current_step();
        self.update_target();
        Ok(())
    }

    /// Handle the trainer's events, advance the clock by every whole second since the
    /// last tick, and send the target if it changed. Call often (several times a second).
    pub fn tick(&mut self, now: Duration) {
        for event in self.trainer.poll_events() {
            self.handle_event(event, now);
        }

        if self.phase == RidePhase::Riding {
            let behind = now.saturating_sub(self.last_second_at);
            if behind > MAX_CATCH_UP {
                tracing::warn!("Ride ticks stopped for {behind:?}; not counting the gap");
                self.last_second_at = now;
            }
            while now.saturating_sub(self.last_second_at) >= Duration::from_secs(1) {
                self.last_second_at += Duration::from_secs(1);
                self.one_second(now);
            }
        } else {
            self.last_second_at = now;
        }

        for event in self.engine.take_events() {
            if let WorkoutEvent::Completed { .. } = event {
                self.say(
                    About::Note,
                    "Workout complete. Keep riding at an easy target, or press End to save.",
                    false,
                );
            }
        }
        self.update_target();
    }

    /// New readings from a sensor.
    pub fn on_measurement(&mut self, now: Duration, measurement: Measurement) {
        if let Some(v) = measurement.power_watts {
            self.latest.power = Some((v, now));
        }
        if let Some(v) = measurement.cadence_rpm {
            self.latest.cadence = Some((v, now));
        }
        if let Some(v) = measurement.heart_rate_bpm {
            self.latest.heart_rate = Some((v, now));
        }
        if let Some(v) = measurement.speed_kmh {
            self.latest.speed = Some((v, now));
        }
    }

    /// Pause: the clock stops and the trainer gets the low target.
    pub fn pause(&mut self) -> Result<(), RideError> {
        if self.phase != RidePhase::Riding {
            return Err(RideError::WrongPhase("pause"));
        }
        self.stop_clock();
        self.phase = RidePhase::Paused;
        self.ramp = None;
        self.update_target();
        Ok(())
    }

    /// Resume after a pause.
    pub fn resume(&mut self, now: Duration) -> Result<(), RideError> {
        if self.phase != RidePhase::Paused {
            return Err(RideError::WrongPhase("resume"));
        }
        if self.is_erg() && self.control_lost {
            self.trainer.send(TrainerCommand::RequestControl);
            self.trainer.send(TrainerCommand::Start);
            self.last_target = None;
        }
        self.control_lost = false;
        self.start_clock();
        self.phase = RidePhase::Riding;
        self.last_second_at = now;
        self.update_target();
        Ok(())
    }

    /// Skip to the next workout step.
    pub fn skip_step(&mut self) -> Result<(), RideError> {
        if !matches!(self.phase, RidePhase::Riding | RidePhase::Paused) || !self.is_erg() {
            return Err(RideError::WrongPhase("skip a step"));
        }
        self.engine
            .skip_segment()
            .map_err(|e| RideError::Workout(e.to_string()))?;
        // The next sample is the new step's.
        self.note_step_change();
        self.update_target();
        Ok(())
    }

    /// End the ride: low target, then Reset to release the trainer; finish the
    /// recording. Returns the ride, or None if nothing was recorded.
    pub fn end(&mut self, ended_at: DateTime<Utc>) -> Option<FinishedRide> {
        if self.phase == RidePhase::Ended {
            return None;
        }
        self.release_trainer();
        if self.engine.is_active() {
            let _ = self.engine.stop();
        }
        self.phase = RidePhase::Ended;
        self.ramp = None;
        match self.recorder.finish(ended_at) {
            Ok((ride, samples)) => Some(FinishedRide {
                ride,
                samples,
                clock_stops: self.clock_stops.clone(),
                lap_ends: self.lap_ends.clone(),
                workout_name: self.workout_name.clone(),
            }),
            Err(e) => {
                tracing::info!("Nothing to save for this ride: {e}");
                None
            }
        }
    }

    /// What the screen shows.
    pub fn view(&self, now: Duration) -> RideView {
        let fresh = |at: Duration| now.saturating_sub(at) <= STALE_AFTER;
        let current = Measurement {
            power_watts: self.latest.power.filter(|(_, at)| fresh(*at)).map(|v| v.0),
            cadence_rpm: self
                .latest
                .cadence
                .filter(|(_, at)| fresh(*at))
                .map(|v| v.0),
            heart_rate_bpm: self
                .latest
                .heart_rate
                .filter(|(_, at)| fresh(*at))
                .map(|v| v.0),
            speed_kmh: self.latest.speed.filter(|(_, at)| fresh(*at)).map(|v| v.0),
        };
        let start = self.messages.len().saturating_sub(MESSAGES_KEPT);
        RideView {
            phase: self.phase,
            elapsed_seconds: self.elapsed_seconds,
            distance_meters: self.distance_meters,
            erg: self.is_erg(),
            target_watts: self.last_target,
            ramping: self.ramp.is_some(),
            workout: self.workout_progress(),
            current,
            messages: self.messages[start..]
                .iter()
                .map(|said| said.message.clone())
                .collect(),
        }
    }

    /// Forget the messages shown so far.
    pub fn dismiss_messages(&mut self) {
        self.messages.clear();
    }

    fn workout_progress(&self) -> Option<WorkoutProgress> {
        let state = self.engine.state()?;
        let steps = state.workout.segments.len();
        let complete = state.status == WorkoutStatus::Completed;
        let progress = state.segment_progress.as_ref();
        let step_index = progress.map_or(if complete { steps } else { 0 }, |p| p.segment_index + 1);
        Some(WorkoutProgress {
            name: state.workout.name.clone(),
            step: step_index,
            steps,
            step_remaining_seconds: progress.map_or(0, |p| p.remaining_seconds),
            step_target_watts: progress.map(|p| p.target_power),
            remaining_seconds: state
                .workout
                .total_duration_seconds
                .saturating_sub(state.total_elapsed_seconds),
            complete,
        })
    }

    /// One second of riding: advance the workout and record a sample.
    fn one_second(&mut self, now: Duration) {
        self.engine.tick();
        if let Some(ramp) = self.ramp.as_mut() {
            ramp.elapsed += 1;
        }
        self.elapsed_seconds += 1;
        self.note_clock_stop();
        // This second was ridden at the old step's target; the next is the new step's.
        self.note_step_change();

        let current = self.view(now).current;
        if let Some(speed) = current.speed_kmh {
            self.distance_meters += f64::from(speed) / 3.6;
        }
        if let Some(power) = current.power_watts {
            self.energy_joules += f64::from(power);
        }
        let mut sample = RideSample::new(self.elapsed_seconds);
        sample.power_watts = current.power_watts;
        sample.cadence_rpm = current.cadence_rpm;
        sample.heart_rate_bpm = current.heart_rate_bpm;
        sample.speed_kmh = current.speed_kmh;
        sample.distance_meters = self.distance_meters;
        // About 1 kcal of food energy per kJ of work on the pedals.
        sample.calories = (self.energy_joules / 1000.0) as u32;
        sample.target_power = if self.is_erg() {
            self.last_target
        } else {
            None
        };
        if let Err(e) = self.recorder.record_sample(sample) {
            tracing::warn!("Could not record a sample: {e}");
        }
    }

    fn handle_event(&mut self, event: TrainerEvent, now: Duration) {
        match event {
            TrainerEvent::CommandDone(ControlWrite::RequestControl) => {
                // The ride has control again.
                self.forget(About::ControlLost);
            }
            TrainerEvent::CommandDone(_) => {}
            TrainerEvent::CommandFailed { write, error } => {
                if let ControlWrite::SetTargetPower(_) = write {
                    // Send it again on the next tick.
                    self.last_target = None;
                }
                // Also after the end: a failed release means the trainer may still be in
                // ERG.
                self.say(
                    About::Note,
                    &format!("The trainer didn't take {}: {error}", describe(write)),
                    true,
                );
            }
            TrainerEvent::LinkLost => {
                if !matches!(self.phase, RidePhase::Riding | RidePhase::Paused) {
                    return;
                }
                self.paused_before_link_lost = self.phase == RidePhase::Paused;
                if self.phase == RidePhase::Riding {
                    // Not `stop_clock`: the engine has its own disconnected state, which
                    // `on_trainer_reconnect` leaves.
                    let _ = self.engine.on_trainer_disconnect();
                    if let Err(e) = self.recorder.pause() {
                        tracing::debug!("Recorder not paused: {e}");
                    }
                }
                self.phase = RidePhase::LinkLost;
                self.last_target = None;
                self.ramp = None;
                self.say(
                    About::LinkLost,
                    "Lost the connection to the trainer. The clock is stopped until it \
                     reconnects.",
                    true,
                );
            }
            TrainerEvent::Reconnected => {
                if self.phase != RidePhase::LinkLost {
                    return;
                }
                self.forget(About::LinkLost);
                self.say(About::Note, "The trainer is connected again.", false);
                if self.is_erg() {
                    self.trainer.send(TrainerCommand::RequestControl);
                    self.trainer.send(TrainerCommand::Start);
                    self.control_lost = false;
                }
                if self.paused_before_link_lost {
                    self.phase = RidePhase::Paused;
                    return;
                }
                // The engine and recorder were paused by the link loss.
                let _ = self.engine.on_trainer_reconnect();
                if let Err(e) = self.recorder.resume() {
                    tracing::warn!("Could not resume recording: {e}");
                }
                self.phase = RidePhase::Riding;
                self.last_second_at = now;
                if self.is_erg() {
                    self.ramp = Some(Ramp {
                        from: self.settings.low_target_watts,
                        elapsed: 0,
                        seconds: self.settings.reconnect_ramp_seconds,
                    });
                }
            }
            TrainerEvent::ControlLost => {
                if !self.is_erg() || !matches!(self.phase, RidePhase::Riding | RidePhase::Paused) {
                    return;
                }
                self.control_lost = true;
                self.last_target = None;
                self.ramp = None;
                if self.phase == RidePhase::Riding {
                    self.stop_clock();
                    self.phase = RidePhase::Paused;
                }
                self.say(
                    About::ControlLost,
                    "The trainer took control away; another app may have connected to it. \
                     The workout is paused: close the other app, then press Resume.",
                    true,
                );
            }
        }
    }

    /// The target the trainer should hold now, and where it comes from.
    fn desired_target(&mut self) -> Option<(u16, TargetSource)> {
        if !self.is_erg() {
            return None;
        }
        let low = (self.settings.low_target_watts, TargetSource::Generated);
        match self.phase {
            RidePhase::Ready | RidePhase::LinkLost | RidePhase::Ended => None,
            // Without control a target would take control back from the other app.
            RidePhase::Paused if self.control_lost => None,
            RidePhase::Paused => Some(low),
            RidePhase::Riding => {
                if self.engine.is_complete() {
                    return Some(low);
                }
                let target = self.engine.current_target_power()?;
                let offset = self.engine.state().map_or(0, |s| s.power_offset);
                let source = if offset == 0 {
                    TargetSource::Workout
                } else {
                    TargetSource::Generated
                };
                match self.ramp {
                    Some(ramp) if ramp.elapsed < ramp.seconds && target > ramp.from => {
                        let span = u32::from(target - ramp.from);
                        let up = span * ramp.elapsed / ramp.seconds;
                        let watts = ramp.from + u16::try_from(up).unwrap_or(0);
                        Some((watts, TargetSource::Generated))
                    }
                    Some(_) => {
                        self.ramp = None;
                        Some((target, source))
                    }
                    None => Some((target, source)),
                }
            }
        }
    }

    fn update_target(&mut self) {
        let Some((watts, source)) = self.desired_target() else {
            return;
        };
        if self.last_target != Some(watts) {
            self.trainer
                .send(TrainerCommand::SetTargetPower { watts, source });
            self.last_target = Some(watts);
        }
    }

    /// Low target, then Reset, unless the link is gone (then nothing can be sent).
    fn release_trainer(&mut self) {
        if !self.is_erg() || matches!(self.phase, RidePhase::Ready | RidePhase::Ended) {
            return;
        }
        if self.phase != RidePhase::LinkLost && !self.control_lost {
            self.trainer.send(TrainerCommand::SetTargetPower {
                watts: self.settings.low_target_watts,
                source: TargetSource::Generated,
            });
        }
        if self.phase != RidePhase::LinkLost {
            self.trainer.send(TrainerCommand::Reset);
        }
        self.last_target = None;
    }

    /// If the second just counted ends later than the seconds counted so far account
    /// for, the clock stood still before it: note for how long.
    fn note_clock_stop(&mut self) {
        let since_start = self
            .last_second_at
            .saturating_sub(self.started_now)
            .as_secs();
        let since_start = u32::try_from(since_start).unwrap_or(u32::MAX);
        let counted = self.elapsed_seconds + self.stopped_seconds;
        if since_start > counted {
            let seconds = since_start - counted;
            self.clock_stops.push(ClockStop {
                after_seconds: self.elapsed_seconds - 1,
                seconds,
            });
            self.stopped_seconds += seconds;
        }
    }

    /// The workout step being ridden, or the step count once the workout is complete.
    fn current_step(&self) -> Option<usize> {
        let state = self.engine.state()?;
        if self.engine.is_complete() {
            return Some(state.workout.segments.len());
        }
        Some(
            state
                .segment_progress
                .as_ref()
                .map_or(0, |p| p.segment_index),
        )
    }

    /// If the step changed, the lap so far ends with the last sample recorded.
    fn note_step_change(&mut self) {
        let step = self.current_step();
        if step == self.step {
            return;
        }
        self.step = step;
        if self.elapsed_seconds > 0 && self.lap_ends.last() != Some(&self.elapsed_seconds) {
            self.lap_ends.push(self.elapsed_seconds);
        }
    }

    fn stop_clock(&mut self) {
        if self.engine.state().map(|s| s.status) == Some(WorkoutStatus::InProgress) {
            let _ = self.engine.pause();
        }
        if let Err(e) = self.recorder.pause() {
            tracing::debug!("Recorder not paused: {e}");
        }
    }

    fn start_clock(&mut self) {
        if self.engine.state().map(|s| s.status) == Some(WorkoutStatus::Paused) {
            let _ = self.engine.resume();
        }
        if let Err(e) = self.recorder.resume() {
            tracing::debug!("Recorder not resumed: {e}");
        }
    }

    fn say(&mut self, about: About, text: &str, is_error: bool) {
        // A failure that repeats every tick is shown once.
        if self
            .messages
            .last()
            .is_some_and(|last| last.message.text == text)
        {
            return;
        }
        if is_error {
            tracing::warn!("{text}");
        } else {
            tracing::info!("{text}");
        }
        self.messages.push(Said {
            message: RideMessage {
                text: text.to_string(),
                is_error,
            },
            about,
        });
        if self.messages.len() > 50 {
            self.messages.remove(0);
        }
    }

    /// The problem `about` is over: its messages go.
    fn forget(&mut self, about: About) {
        self.messages.retain(|said| said.about != about);
    }
}

/// A control write in words, for the rider.
fn describe(write: ControlWrite) -> String {
    match write {
        ControlWrite::RequestControl => "the request for control".to_string(),
        ControlWrite::StartOrResume => "the start command".to_string(),
        ControlWrite::SetTargetPower(watts) => format!("the {watts} W target"),
        ControlWrite::Reset => "the Reset that releases it".to_string(),
    }
}

#[cfg(test)]
#[path = "controller_tests.rs"]
mod tests;
