//! The ride controller: runs a ride from start to end. It owns the workout engine, the
//! trainer and the recorder, ticks once a second, sends ERG targets when they change,
//! records a sample each second, and handles pause, resume, skip and end.
//!
//! The trainer holds the workout's power target (ERG), or:
//! - during a free-ride step, and when the rider switches to gears mode, the power the
//!   rider's virtual gear needs at their cadence on a road whose grade they set
//!   (`crate::gearing`). Shifting moves the gear; the target follows the cadence within a
//!   limit on how fast it changes, and like every target the app makes up it never goes
//!   above the steady max;
//! - when spiral protection lets go because the cadence stayed too low, a low resistance
//!   level, until the rider spins back up.
//!
//! In a heart-rate ride, ERG holds watts that move slowly to hold the rider's heart rate
//! (`super::heart_rate`), and the intensity keys move the target heart rate.
//!
//! Back in ERG, the target ramps up from the power the rider was making. The rider can
//! also scale the workout's targets (intensity); above 100% they stop at the steady max.
//! A short beep counts down the last 3 seconds of each timed step, and another marks the
//! change.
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

use std::ops::RangeInclusive;
use std::time::Duration;

use chrono::{DateTime, Utc};
use thiserror::Error;
use uuid::Uuid;

use super::heart_rate::{HeartRateEvent, HeartRateHold, HeartRateRules};
use crate::gearing::{Drivetrain, Road, VirtualShifter};
use crate::recording::recorder::RideRecorder;
use crate::recording::types::{ClockStop, Ride, RideSample};
use crate::trainer::{ControlWrite, TargetSource, Trainer, TrainerCommand, TrainerEvent};
use crate::workouts::engine::{WorkoutEngine, WorkoutEvent};
use crate::workouts::types::Workout;

/// A reading older than this isn't shown or recorded.
const STALE_AFTER: Duration = Duration::from_secs(3);

/// If the ticks stop for longer than this (the computer slept), the gap isn't counted as
/// ride time.
const MAX_CATCH_UP: Duration = Duration::from_secs(5);

/// How many messages the view keeps.
const MESSAGES_KEPT: usize = 4;

/// How far the rider can scale the workout's targets, in percent.
pub const INTENSITY_PERCENT: RangeInclusive<u16> = 50..=150;

/// How many seconds before a step change the countdown beeps start.
const COUNTDOWN_SECONDS: u32 = 3;

/// The settings a ride needs.
#[derive(Debug, Clone, PartialEq)]
pub struct RideSettings {
    pub ftp_watts: u16,
    /// Sent on pause and end, and where the ramp starts after a reconnect.
    pub low_target_watts: u16,
    /// Targets the app makes up (intensity above 100%) stop here.
    pub steady_max_watts: u16,
    /// How long the ramp after a reconnect takes.
    pub reconnect_ramp_seconds: u32,
    /// How long the ramp back to the ERG target takes after resistance mode.
    pub return_ramp_seconds: u32,
    pub spiral: SpiralRules,
    pub pedaling: PedalRules,
    pub gears: GearRules,
    /// For a heart-rate ride.
    pub heart_rate: HeartRateRules,
    /// Beep before and at each step change.
    pub interval_beeps: bool,
}

/// The virtual gears and the road.
#[derive(Debug, Clone, PartialEq)]
pub struct GearRules {
    pub drivetrain: Drivetrain,
    /// 1 is the easiest.
    pub start_gear: usize,
    /// Rider and bike.
    pub mass_kg: f64,
    pub rolling_resistance: f64,
    /// CdA × air density, in kg/m.
    pub air_drag_kg_per_m: f64,
    pub grade_step_percent: f64,
    /// The grade goes from minus this to this.
    pub max_grade_percent: f64,
    pub max_change_watts_per_second: f64,
}

/// ERG spiral protection: when the cadence stays low in ERG, the trainer lets go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpiralRules {
    pub enabled: bool,
    /// Below this cadence for `below_seconds`, ERG lets go.
    pub below_rpm: u8,
    pub below_seconds: u32,
    /// At or above this cadence for `recover_seconds`, ERG comes back.
    pub recover_rpm: u8,
    pub recover_seconds: u32,
    /// The resistance meanwhile, in % of the trainer's range.
    pub resistance_percent: u8,
}

/// Starting and pausing the clock by pedaling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PedalRules {
    /// The ride waits, at a light load, until the rider pedals.
    pub wait_to_start: bool,
    /// No cadence for `stop_seconds` pauses the clock; pedaling carries on after any pause
    /// the trainer's control allows.
    pub auto_pause: bool,
    /// Pedaling is at least this cadence for `start_seconds`.
    pub start_rpm: u8,
    pub start_seconds: u32,
    pub stop_seconds: u32,
}

impl PedalRules {
    /// Neither waiting nor pausing by pedaling.
    pub const OFF: PedalRules = PedalRules {
        wait_to_start: false,
        auto_pause: false,
        start_rpm: 70,
        start_seconds: 2,
        stop_seconds: 5,
    };
}

/// What the trainer was last told to hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrainerHold {
    /// ERG at this power (also in gears, where the gear sets it).
    Power(u16),
    /// Resistance at this % of the trainer's range: the rider's pedaling sets the power.
    /// Spiral protection uses it.
    Resistance(u8),
}

/// What sets the trainer's load while riding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drive {
    /// ERG at the workout's (or the heart-rate ride's) target.
    Erg,
    /// The virtual gear at the rider's cadence.
    Gears,
    /// Spiral protection's low resistance.
    Spiral,
}

/// A sound for the rider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RideSound {
    /// One of the last 3 seconds of a timed step.
    Countdown,
    /// A new step starts (or the workout is complete).
    Change,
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
    /// Started, waiting for the rider to pedal before the clock runs; the trainer holds a
    /// light load.
    Waiting,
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
    /// Spiral protection let go: goes when ERG comes back.
    Spiral,
    /// No heart rate in a heart-rate ride: goes when it's back.
    HeartRate,
    /// The workout is complete: goes when the ride ends.
    Complete,
    /// The clock stopped because the rider stopped pedaling: goes when it runs again.
    AutoPause,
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
    pub step_elapsed_seconds: u32,
    /// None for a lap step, which lasts until the rider skips it.
    pub step_remaining_seconds: Option<u32>,
    /// The step's own target, before intensity; None during a free-ride step.
    pub step_target_watts: Option<u16>,
    /// The step has no ERG target: the trainer is in resistance mode at the rider's level.
    pub free_ride: bool,
    /// Shown at the start of the step.
    pub cues: Vec<String>,
    /// What's left of the fixed-length steps (lap steps count none).
    pub remaining_seconds: u32,
    pub complete: bool,
    /// The step after this one.
    pub next: Option<NextStep>,
}

/// A look at the next step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NextStep {
    /// None for a lap step.
    pub seconds: Option<u32>,
    /// ERG's target at its start and end, at the current intensity; the same for a steady
    /// step. None for a free ride.
    pub watts: Option<(u16, u16)>,
}

/// What the screen shows.
#[derive(Debug, Clone, PartialEq)]
pub struct RideView {
    pub phase: RidePhase,
    /// Ride time so far (paused and disconnected time not counted).
    pub elapsed_seconds: u32,
    pub distance_meters: f64,
    /// Whether this ride controls the trainer (a free ride doesn't).
    pub controls_trainer: bool,
    /// What the trainer was last told to hold (before the filter's clamps).
    pub hold: Option<TrainerHold>,
    /// Ramping back up after a reconnect or resistance mode.
    pub ramping: bool,
    /// The rider switched to gears mode.
    pub gears_mode: bool,
    /// The gear and the road, while the gears set the load (gears mode or a free-ride
    /// step).
    pub gears: Option<GearView>,
    /// A heart-rate ride's target.
    pub heart_rate: Option<HeartRateView>,
    /// Spiral protection let go of ERG.
    pub spiral: bool,
    /// Pedaling at this cadence starts the clock (waiting to start, or paused).
    pub pedal_to_go_rpm: Option<u8>,
    /// The workout's targets are scaled by this.
    pub intensity_percent: u16,
    pub workout: Option<WorkoutProgress>,
    /// Current readings (stale ones left out).
    pub current: Measurement,
    /// Newest last.
    pub messages: Vec<RideMessage>,
}

/// The virtual gear and the road, for the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GearView {
    /// 1 is the easiest.
    pub gear: usize,
    pub gears: usize,
    pub grade_percent: f64,
    /// The virtual bike's speed at the current cadence.
    pub speed_kmh: f64,
}

/// A heart-rate ride, for the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeartRateView {
    pub target_bpm: u8,
    /// The watts it holds now.
    pub watts: u16,
    /// No heart rate has come for a while: the watts wait.
    pub lost: bool,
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

/// Ramping back up to the workout's target after a reconnect or resistance mode.
#[derive(Debug, Clone, Copy)]
struct Ramp {
    from: u16,
    elapsed: u32,
    seconds: u32,
}

/// Spiral protection's count of low and recovered seconds.
#[derive(Debug, Clone, Copy, Default)]
struct SpiralWatch {
    /// ERG has let go.
    active: bool,
    /// Seconds in a row below the threshold (or at or above recovery, while active).
    seconds: u32,
}

/// Pedaling seconds, for starting and pausing the clock.
#[derive(Debug, Clone, Copy, Default)]
struct PedalWatch {
    /// The cadence has been under the start cadence since the clock last stopped, so
    /// pedaling may start it. A pause by hand while pedaling isn't undone at once.
    armed: bool,
    /// Seconds in a row at the start cadence (while stopped), or without cadence (while
    /// riding).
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
    /// None for a ride without ERG.
    engine: Option<WorkoutEngine>,
    recorder: RideRecorder,
    settings: RideSettings,
    workout_name: Option<String>,
    phase: RidePhase,
    /// The ride was paused (or waiting to start) when the link was lost.
    paused_before_link_lost: bool,
    waiting_before_link_lost: bool,
    /// When `start` was called, on the tick clock and the wall clock: the recording starts
    /// when the clock first runs.
    start_called_now: Duration,
    start_called_at: Option<DateTime<Utc>>,
    /// Counts the pedaling seconds, on its own clock so it runs whatever the phase.
    pedal: PedalWatch,
    last_pedal_check: Duration,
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
    /// The time of the last call that passed one in.
    now: Duration,
    /// What the trainer was last told, as requested (the filter may clamp it).
    last_hold: Option<TrainerHold>,
    ramp: Option<Ramp>,
    /// What set the load at the last update while riding; None when not riding.
    drive: Option<Drive>,
    gears_mode: bool,
    shifter: VirtualShifter,
    /// The gears' latest power target, at most the steady max.
    gear_watts: u16,
    /// After a reconnect the gears start from the low target, like ERG's ramp.
    gears_from_low: bool,
    /// For a heart-rate ride.
    heart_rate: Option<HeartRateHold>,
    intensity_percent: u16,
    spiral: SpiralWatch,
    sounds: Vec<RideSound>,
    messages: Vec<Said>,
}

impl<T: Trainer> RideController<T> {
    /// A ride on `trainer`: ERG through `workout`, or a free ride without one.
    pub fn new(
        trainer: T,
        settings: RideSettings,
        workout: Option<Workout>,
    ) -> Result<Self, RideError> {
        let engine = workout
            .as_ref()
            .map(|w| WorkoutEngine::new(w, settings.ftp_watts))
            .transpose()
            .map_err(|e| RideError::Workout(e.to_string()))?;
        let workout_name = workout.map(|w| w.name);
        let gears = &settings.gears;
        let road = Road {
            grade_percent: 0.0,
            crr: gears.rolling_resistance,
            cw: gears.air_drag_kg_per_m,
            wind_mps: 0.0,
        };
        let shifter = VirtualShifter::new(
            gears.drivetrain.clone(),
            gears.mass_kg,
            road,
            gears.start_gear,
            gears.max_change_watts_per_second,
        );
        Ok(Self {
            trainer,
            engine,
            recorder: RideRecorder::with_defaults(),
            settings,
            workout_name,
            phase: RidePhase::Ready,
            paused_before_link_lost: false,
            waiting_before_link_lost: false,
            start_called_now: Duration::ZERO,
            start_called_at: None,
            pedal: PedalWatch::default(),
            last_pedal_check: Duration::ZERO,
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
            now: Duration::ZERO,
            last_hold: None,
            ramp: None,
            drive: None,
            gears_mode: false,
            shifter,
            gear_watts: 0,
            gears_from_low: false,
            heart_rate: None,
            intensity_percent: 100,
            spiral: SpiralWatch::default(),
            sounds: Vec::new(),
            messages: Vec::new(),
        })
    }

    /// Make this a heart-rate ride: ERG holds watts that move to hold `target_bpm`,
    /// within the settings' heart-rate limits. The workout only gives the ride its length.
    pub fn with_heart_rate(mut self, target_bpm: u8) -> Self {
        self.heart_rate = Some(HeartRateHold::new(self.settings.heart_rate, target_bpm));
        self
    }

    /// Whether this ride controls the trainer.
    pub fn is_erg(&self) -> bool {
        self.engine.is_some()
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

    /// Start the ride: take control of the trainer, then either run the clock or, with
    /// `wait_to_start`, hold a light load until the rider pedals.
    pub fn start(&mut self, now: Duration, started_at: DateTime<Utc>) -> Result<(), RideError> {
        if self.phase != RidePhase::Ready {
            return Err(RideError::WrongPhase("start"));
        }
        if self.is_erg() {
            self.trainer.send(TrainerCommand::RequestControl);
            self.trainer.send(TrainerCommand::Start);
        }
        self.start_called_now = now;
        self.start_called_at = Some(started_at);
        self.now = now;
        self.last_pedal_check = now;
        self.pedal = PedalWatch {
            armed: true,
            seconds: 0,
        };
        if self.settings.pedaling.wait_to_start {
            self.phase = RidePhase::Waiting;
            self.update_target();
            Ok(())
        } else {
            self.run_clock(now)
        }
    }

    /// The clock runs for the first time: the recording starts now.
    fn run_clock(&mut self, now: Duration) -> Result<(), RideError> {
        let waited = chrono::Duration::from_std(now.saturating_sub(self.start_called_now))
            .unwrap_or_default();
        let started_at = self.start_called_at.unwrap_or_default() + waited;
        self.recorder
            .start(Uuid::nil(), self.settings.ftp_watts, started_at)
            .map_err(|e| RideError::Workout(e.to_string()))?;
        if let Some(engine) = self.engine.as_mut() {
            engine.start();
        }
        let waited = self.phase == RidePhase::Waiting;
        self.phase = RidePhase::Riding;
        self.started_now = now;
        self.last_second_at = now;
        self.now = self.now.max(now);
        self.step = self.current_step();
        if waited {
            self.ramp_up_from_rider();
        }
        self.update_target();
        Ok(())
    }

    /// After a light load, ERG ramps from the power the rider makes to the target.
    fn ramp_up_from_rider(&mut self) {
        if self.is_erg() {
            self.ramp = Some(Ramp {
                from: self.power_now().unwrap_or(self.settings.low_target_watts),
                elapsed: 0,
                seconds: self.settings.return_ramp_seconds,
            });
        }
    }

    /// Once a second, whatever the phase: pedaling starts or carries on the ride, and no
    /// cadence pauses it.
    fn watch_pedaling(&mut self, now: Duration) {
        let rules = self.settings.pedaling;
        let current = self.view(now).current;
        // Until the trainer has sent a cadence nothing counts; after that, no fresh
        // cadence is 0 rpm.
        if self.latest.cadence.is_none() {
            return;
        }
        let cadence = current.cadence_rpm.unwrap_or(0);
        let may_start = match self.phase {
            RidePhase::Waiting => true,
            RidePhase::Paused => rules.auto_pause,
            _ => false,
        } && !self.control_lost;
        if may_start {
            if cadence < rules.start_rpm {
                self.pedal = PedalWatch {
                    armed: true,
                    seconds: 0,
                };
                return;
            }
            if !self.pedal.armed {
                return;
            }
            self.pedal.seconds += 1;
            if self.pedal.seconds < rules.start_seconds {
                return;
            }
            self.pedal = PedalWatch::default();
            let started = if self.phase == RidePhase::Waiting {
                self.run_clock(now)
            } else {
                self.resume(now).map(|()| self.ramp_up_from_rider())
            };
            if let Err(e) = started {
                self.say(About::Note, &format!("The ride couldn't start: {e}"), true);
            }
            return;
        }
        if self.phase == RidePhase::Riding && rules.auto_pause {
            if cadence > 0 {
                self.pedal.seconds = 0;
                return;
            }
            self.pedal.seconds += 1;
            if self.pedal.seconds >= rules.stop_seconds && self.pause().is_ok() {
                // Stopped pedaling: pedaling again may carry on.
                self.pedal = PedalWatch {
                    armed: true,
                    seconds: 0,
                };
                self.say(
                    About::AutoPause,
                    &format!(
                        "Paused: you stopped pedaling. Pedal at {} rpm or more to carry on.",
                        rules.start_rpm
                    ),
                    false,
                );
            }
        }
    }

    /// Handle the trainer's events, advance the clock by every whole second since the
    /// last tick, and send the target if it changed. Call often (several times a second).
    pub fn tick(&mut self, now: Duration) {
        self.now = self.now.max(now);
        for event in self.trainer.poll_events() {
            self.handle_event(event, now);
        }

        if matches!(
            self.phase,
            RidePhase::Waiting | RidePhase::Riding | RidePhase::Paused
        ) {
            if now.saturating_sub(self.last_pedal_check) > MAX_CATCH_UP {
                self.last_pedal_check = now;
            }
            while now.saturating_sub(self.last_pedal_check) >= Duration::from_secs(1) {
                self.last_pedal_check += Duration::from_secs(1);
                self.watch_pedaling(now);
            }
        } else {
            self.last_pedal_check = now;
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

        let events = self
            .engine
            .as_mut()
            .map(WorkoutEngine::take_events)
            .unwrap_or_default();
        for event in events {
            if event == WorkoutEvent::Completed {
                self.say(
                    About::Complete,
                    "Workout complete. Keep riding at an easy target, or press End to save.",
                    false,
                );
            }
        }
        self.update_target();
    }

    /// New readings from a sensor.
    pub fn on_measurement(&mut self, now: Duration, measurement: Measurement) {
        self.now = self.now.max(now);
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
        // Pedaling carries on only once the rider has slowed down.
        self.pedal = PedalWatch::default();
        self.update_target();
        Ok(())
    }

    /// Resume after a pause, or start the clock of a ride waiting for pedaling.
    pub fn resume(&mut self, now: Duration) -> Result<(), RideError> {
        if self.phase == RidePhase::Waiting {
            if self.control_lost {
                self.trainer.send(TrainerCommand::RequestControl);
                self.trainer.send(TrainerCommand::Start);
                self.last_hold = None;
                self.control_lost = false;
            }
            return self.run_clock(now);
        }
        if self.phase != RidePhase::Paused {
            return Err(RideError::WrongPhase("resume"));
        }
        self.forget(About::AutoPause);
        self.pedal = PedalWatch::default();
        if self.is_erg() && self.control_lost {
            self.trainer.send(TrainerCommand::RequestControl);
            self.trainer.send(TrainerCommand::Start);
            self.last_hold = None;
        }
        self.control_lost = false;
        self.start_clock();
        self.phase = RidePhase::Riding;
        self.last_second_at = now;
        self.now = self.now.max(now);
        // Spiral protection keeps its hold through a pause, but counts afresh.
        self.spiral.seconds = 0;
        self.update_target();
        Ok(())
    }

    /// Scale the workout's targets by `by_percent` more (or less), within
    /// [`INTENSITY_PERCENT`]. In a heart-rate ride, move the target heart rate by that
    /// many bpm instead.
    pub fn change_intensity(&mut self, by_percent: i16) -> Result<(), RideError> {
        self.check_controls("change the intensity")?;
        if let Some(hold) = self.heart_rate.as_mut() {
            hold.change_target(by_percent);
            return Ok(());
        }
        let wanted = i32::from(self.intensity_percent) + i32::from(by_percent);
        let wanted = wanted.clamp(
            i32::from(*INTENSITY_PERCENT.start()),
            i32::from(*INTENSITY_PERCENT.end()),
        );
        self.intensity_percent = u16::try_from(wanted).unwrap_or(100);
        self.update_target();
        Ok(())
    }

    /// One gear harder (`up`) or easier, in gears mode or a free-ride step; the new
    /// gear's power applies at once. In ERG the workout sets the load, so shifting does
    /// nothing.
    pub fn shift(&mut self, up: bool) -> Result<(), RideError> {
        self.check_controls("shift")?;
        if !self.in_gears() {
            return Err(RideError::WrongPhase("shift in ERG"));
        }
        if self.shifter.shift(up) && self.drive == Some(Drive::Gears) {
            self.gears_second(0.0);
        }
        self.update_target();
        Ok(())
    }

    /// The road one step steeper (`up`) or flatter, in gears mode or a free-ride step.
    /// The power follows within the change limit.
    pub fn change_grade(&mut self, up: bool) -> Result<(), RideError> {
        self.check_controls("change the grade")?;
        if !self.in_gears() {
            return Err(RideError::WrongPhase("change the grade in ERG"));
        }
        let rules = &self.settings.gears;
        let step = rules.grade_step_percent;
        let steps =
            (self.shifter.road().grade_percent / step).round() + if up { 1.0 } else { -1.0 };
        let grade = (steps * step).clamp(-rules.max_grade_percent, rules.max_grade_percent);
        // Whole hundredths, and no -0.
        let grade = (grade * 100.0).round() / 100.0 + 0.0;
        self.shifter.set_grade(grade);
        Ok(())
    }

    /// Switch between ERG and gears mode. Back in ERG, the target ramps up from the power
    /// the rider was making.
    pub fn switch_mode(&mut self) -> Result<(), RideError> {
        self.check_controls("switch modes")?;
        self.gears_mode = !self.gears_mode;
        self.update_target();
        Ok(())
    }

    /// The sounds since the last call.
    pub fn take_sounds(&mut self) -> Vec<RideSound> {
        std::mem::take(&mut self.sounds)
    }

    /// Skip to the next workout step.
    pub fn skip_step(&mut self) -> Result<(), RideError> {
        if !matches!(self.phase, RidePhase::Riding | RidePhase::Paused) {
            return Err(RideError::WrongPhase("skip a step"));
        }
        let Some(engine) = self.engine.as_mut() else {
            return Err(RideError::WrongPhase("skip a step"));
        };
        engine
            .skip()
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
        if let Some(engine) = self.engine.as_mut() {
            engine.pause();
        }
        self.phase = RidePhase::Ended;
        self.ramp = None;
        self.sounds.clear();
        // What these said is over once the ride is. Failures and lost links stay: the
        // rider must still see that the trainer may not have been released.
        self.forget(About::Complete);
        self.forget(About::Spiral);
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
            controls_trainer: self.is_erg(),
            hold: self.last_hold,
            ramping: self.ramp.is_some(),
            gears_mode: self.gears_mode,
            gears: (self.is_erg() && self.in_gears() && self.phase != RidePhase::Ended).then(
                || GearView {
                    gear: self.shifter.gear().number,
                    gears: self.shifter.gear_count(),
                    grade_percent: self.shifter.road().grade_percent,
                    speed_kmh: self
                        .shifter
                        .virtual_speed_kmh(current.cadence_rpm.map_or(0.0, f64::from)),
                },
            ),
            heart_rate: self.heart_rate.as_ref().map(|hold| HeartRateView {
                target_bpm: hold.target_bpm(),
                watts: hold.watts(),
                lost: hold.lost(),
            }),
            spiral: self.spiral.active,
            pedal_to_go_rpm: self.pedal_to_go_rpm(),
            intensity_percent: self.intensity_percent,
            workout: self.workout_progress(),
            current,
            messages: self.messages[start..]
                .iter()
                .map(|said| said.message.clone())
                .collect(),
        }
    }

    /// The cadence that starts the clock now, if pedaling can start it.
    fn pedal_to_go_rpm(&self) -> Option<u8> {
        let rules = self.settings.pedaling;
        let may = match self.phase {
            RidePhase::Waiting => true,
            RidePhase::Paused => rules.auto_pause,
            _ => false,
        };
        (may && !self.control_lost).then_some(rules.start_rpm)
    }

    /// Forget the messages shown so far.
    pub fn dismiss_messages(&mut self) {
        self.messages.clear();
    }

    fn workout_progress(&self) -> Option<WorkoutProgress> {
        let engine = self.engine.as_ref()?;
        let progress = engine.progress();
        Some(WorkoutProgress {
            name: self.workout_name.clone().unwrap_or_default(),
            step: if progress.complete {
                progress.steps
            } else {
                progress.step_index + 1
            },
            steps: progress.steps,
            step_elapsed_seconds: progress.step_elapsed_seconds,
            step_remaining_seconds: progress.step_remaining_seconds,
            step_target_watts: engine.target_watts(),
            free_ride: engine.in_free_ride(),
            cues: engine.step().map(|s| s.cues.clone()).unwrap_or_default(),
            remaining_seconds: progress.remaining_seconds,
            complete: progress.complete,
            next: engine.upcoming_step().map(|step| {
                let at = |fraction| {
                    let watts = step.target.watts_at(self.settings.ftp_watts, fraction)?;
                    // Rounded the way the engine rounds a target.
                    let watts = watts.round().clamp(0.0, f64::from(u16::MAX)) as u16;
                    Some(self.with_intensity(watts).0)
                };
                NextStep {
                    seconds: step.fixed_seconds(),
                    watts: at(0.0).zip(at(1.0)),
                }
            }),
        })
    }

    /// One second of riding: advance the workout, watch the cadence, and record a
    /// sample.
    fn one_second(&mut self, now: Duration) {
        let step_before = self.current_step();
        if let Some(engine) = self.engine.as_mut() {
            engine.tick();
        }
        if let Some(ramp) = self.ramp.as_mut() {
            ramp.elapsed += 1;
        }
        self.elapsed_seconds += 1;
        self.note_clock_stop();
        // This second was ridden at the old step's target; the next is the new step's.
        self.note_step_change();
        self.beep(step_before);

        let current = self.view(now).current;
        self.watch_cadence(current.cadence_rpm);
        let in_gears = self.drive == Some(Drive::Gears);
        let cadence = current.cadence_rpm.map(f64::from);
        if in_gears {
            self.gears_second(1.0);
        }
        if self.drive == Some(Drive::Erg) {
            self.follow_heart_rate(current.heart_rate_bpm);
        }
        // In gears the virtual bike's speed counts, not the trainer's flywheel.
        let speed_kmh = if in_gears {
            Some(self.shifter.virtual_speed_kmh(cadence.unwrap_or(0.0)) as f32)
        } else {
            current.speed_kmh
        };
        if let Some(speed) = speed_kmh {
            self.distance_meters += f64::from(speed) / 3.6;
        }
        if let Some(power) = current.power_watts {
            self.energy_joules += f64::from(power);
        }
        let mut sample = RideSample::new(self.elapsed_seconds);
        sample.power_watts = current.power_watts;
        sample.cadence_rpm = current.cadence_rpm;
        sample.heart_rate_bpm = current.heart_rate_bpm;
        sample.speed_kmh = speed_kmh;
        sample.distance_meters = self.distance_meters;
        // About 1 kcal of food energy per kJ of work on the pedals.
        sample.calories = (self.energy_joules / 1000.0) as u32;
        // Only ERG targets: the gears' power follows the rider.
        sample.target_power = match self.last_hold {
            Some(TrainerHold::Power(watts)) if self.is_erg() && !in_gears => Some(watts),
            _ => None,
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
                if write.is_target() {
                    // Send it again on the next tick.
                    self.last_hold = None;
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
                if !matches!(
                    self.phase,
                    RidePhase::Waiting | RidePhase::Riding | RidePhase::Paused
                ) {
                    return;
                }
                self.paused_before_link_lost = self.phase == RidePhase::Paused;
                self.waiting_before_link_lost = self.phase == RidePhase::Waiting;
                if self.phase == RidePhase::Riding {
                    self.stop_clock();
                }
                self.phase = RidePhase::LinkLost;
                self.last_hold = None;
                self.ramp = None;
                self.end_spiral();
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
                self.end_spiral();
                self.say(About::Note, "The trainer is connected again.", false);
                if self.is_erg() {
                    self.trainer.send(TrainerCommand::RequestControl);
                    self.trainer.send(TrainerCommand::Start);
                    self.control_lost = false;
                }
                if self.waiting_before_link_lost {
                    self.phase = RidePhase::Waiting;
                    return;
                }
                if self.paused_before_link_lost {
                    self.phase = RidePhase::Paused;
                    return;
                }
                // The engine and recorder were paused by the link loss.
                self.start_clock();
                self.phase = RidePhase::Riding;
                self.last_second_at = now;
                if self.is_erg() {
                    self.gears_from_low = true;
                    self.ramp = Some(Ramp {
                        from: self.settings.low_target_watts,
                        elapsed: 0,
                        seconds: self.settings.reconnect_ramp_seconds,
                    });
                }
            }
            TrainerEvent::ControlLost => {
                if !self.is_erg()
                    || !matches!(
                        self.phase,
                        RidePhase::Waiting | RidePhase::Riding | RidePhase::Paused
                    )
                {
                    return;
                }
                self.control_lost = true;
                self.last_hold = None;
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

    /// What the trainer should hold now (and, for power, where it comes from).
    fn desired_hold(&mut self) -> Option<(TrainerHold, TargetSource)> {
        if self.phase != RidePhase::Riding {
            // Whatever drives the load starts afresh when riding does.
            self.drive = None;
        }
        let engine = self.engine.as_ref()?;
        let low_watts = self.settings.low_target_watts;
        let low = (TrainerHold::Power(low_watts), TargetSource::Generated);
        match self.phase {
            RidePhase::Ready | RidePhase::LinkLost | RidePhase::Ended => None,
            // Without control a target would take control back from the other app.
            RidePhase::Waiting | RidePhase::Paused if self.control_lost => None,
            // A light load to spin up against, as spiral protection holds.
            RidePhase::Waiting => Some((
                TrainerHold::Resistance(self.settings.spiral.resistance_percent),
                TargetSource::Generated,
            )),
            RidePhase::Paused => Some(low),
            RidePhase::Riding => {
                let drive = if self.spiral.active {
                    Drive::Spiral
                } else if self.in_gears() {
                    Drive::Gears
                } else {
                    Drive::Erg
                };
                let before = self.drive.replace(drive);
                let entering = before != Some(drive);
                match drive {
                    Drive::Spiral => {
                        // A ramp starts afresh when ERG comes back.
                        self.ramp = None;
                        let percent = self.settings.spiral.resistance_percent;
                        return Some((TrainerHold::Resistance(percent), TargetSource::Generated));
                    }
                    Drive::Gears => {
                        self.ramp = None;
                        if entering {
                            // From the power the rider makes (after a reconnect, the low
                            // target), within the change limit.
                            let from = if std::mem::take(&mut self.gears_from_low) {
                                low_watts
                            } else {
                                self.power_now().unwrap_or(low_watts)
                            }
                            .min(self.settings.steady_max_watts);
                            self.shifter.restart(Some(f64::from(from)));
                            self.gear_watts = from;
                        }
                        return Some((
                            TrainerHold::Power(self.gear_watts),
                            TargetSource::Generated,
                        ));
                    }
                    Drive::Erg => {}
                }
                if entering {
                    self.gears_from_low = false;
                    if let Some(hold) = self.heart_rate.as_mut() {
                        hold.restart();
                    }
                }
                // Once the workout is complete the trainer holds the low target.
                let Some(step_target) = engine.target_watts() else {
                    return Some(low);
                };
                let (target, source) = match &self.heart_rate {
                    Some(hold) => (hold.watts(), TargetSource::Generated),
                    None => self.with_intensity(step_target),
                };
                if entering && matches!(before, Some(Drive::Gears | Drive::Spiral)) {
                    // Back from gears or spiral protection: ramp up from the power the
                    // rider makes.
                    let from = self.power_now().unwrap_or(low_watts);
                    self.ramp = Some(Ramp {
                        from,
                        elapsed: 0,
                        seconds: self.settings.return_ramp_seconds,
                    });
                }
                let watts = match self.ramp {
                    Some(ramp) if ramp.elapsed < ramp.seconds && target > ramp.from => {
                        let span = u32::from(target - ramp.from);
                        let up = span * ramp.elapsed / ramp.seconds;
                        let watts = ramp.from + u16::try_from(up).unwrap_or(0);
                        return Some((TrainerHold::Power(watts), TargetSource::Generated));
                    }
                    Some(_) => {
                        self.ramp = None;
                        target
                    }
                    None => target,
                };
                Some((TrainerHold::Power(watts), source))
            }
        }
    }

    fn update_target(&mut self) {
        let Some((hold, source)) = self.desired_hold() else {
            return;
        };
        if self.last_hold != Some(hold) {
            self.trainer.send(match hold {
                TrainerHold::Power(watts) => TrainerCommand::SetTargetPower { watts, source },
                TrainerHold::Resistance(percent) => TrainerCommand::SetResistance { percent },
            });
            self.last_hold = Some(hold);
        }
    }

    /// The workout's target scaled by the intensity. Below 100% it is still the
    /// workout's; above, the app made it up, so it stops at the steady max (but never
    /// below the workout's own target).
    fn with_intensity(&self, target: u16) -> (u16, TargetSource) {
        let intensity = u32::from(self.intensity_percent);
        let scaled = (u32::from(target) * intensity + 50) / 100;
        if intensity <= 100 {
            return (
                u16::try_from(scaled).unwrap_or(target),
                TargetSource::Workout,
            );
        }
        let capped = scaled.min(u32::from(self.settings.steady_max_watts));
        match u16::try_from(capped) {
            Ok(watts) if watts > target => (watts, TargetSource::Generated),
            _ => (target, TargetSource::Workout),
        }
    }

    /// Whether the gears set the load (unless spiral protection holds it): the rider
    /// switched to gears mode, or the step is a free ride.
    fn in_gears(&self) -> bool {
        self.gears_mode || self.engine.as_ref().is_some_and(|e| e.in_free_ride())
    }

    /// The gears' power after `dt_s` seconds at the cadence now. Like every target the
    /// app makes up it stops at the steady max, and so does the change limit's start, so
    /// an easier gear is felt at once.
    fn gears_second(&mut self, dt_s: f64) {
        let max = f64::from(self.settings.steady_max_watts);
        let cadence = self.cadence_now();
        let watts = self.shifter.update(cadence, dt_s);
        if watts > max {
            self.shifter.restart(Some(max));
        }
        self.gear_watts = whole_watts(watts.min(max));
    }

    /// The cadence now, if the reading is fresh.
    fn cadence_now(&self) -> Option<f64> {
        self.latest
            .cadence
            .filter(|(_, at)| self.now.saturating_sub(*at) <= STALE_AFTER)
            .map(|(rpm, _)| f64::from(rpm))
    }

    /// A riding second of a heart-rate ride while ERG holds its watts.
    fn follow_heart_rate(&mut self, heart_rate: Option<u8>) {
        let complete = self
            .engine
            .as_ref()
            .is_none_or(|engine| engine.target_watts().is_none());
        let Some(hold) = self.heart_rate.as_mut().filter(|_| !complete) else {
            return;
        };
        match hold.second(heart_rate) {
            Some(HeartRateEvent::Lost(watts)) => {
                let seconds = self.settings.heart_rate.no_heart_rate_seconds;
                self.say(
                    About::HeartRate,
                    &format!(
                        "No heart rate for {seconds} s: holding {watts} W until it's back. \
                         Check the strap."
                    ),
                    true,
                );
            }
            Some(HeartRateEvent::Back) => self.forget(About::HeartRate),
            Some(HeartRateEvent::Raised(watts) | HeartRateEvent::Lowered(watts)) => {
                tracing::info!("Heart-rate ride: now {watts} W");
            }
            None => {}
        }
    }

    /// The rider's controls work while the ride controls the trainer and isn't over.
    fn check_controls(&self, what: &'static str) -> Result<(), RideError> {
        let live = matches!(
            self.phase,
            RidePhase::Riding | RidePhase::Paused | RidePhase::LinkLost
        );
        if self.is_erg() && live {
            Ok(())
        } else {
            Err(RideError::WrongPhase(what))
        }
    }

    /// The power the rider makes now, if the reading is fresh.
    fn power_now(&self) -> Option<u16> {
        self.latest
            .power
            .filter(|(_, at)| self.now.saturating_sub(*at) <= STALE_AFTER)
            .map(|(watts, _)| watts)
    }

    /// Spiral protection: in ERG, a cadence below the threshold for long enough lets go
    /// of ERG; back at the recovery cadence for long enough, ERG returns. Until the
    /// trainer has sent a cadence, nothing happens; after that, no fresh cadence counts
    /// as 0 rpm (the rider stopped).
    fn watch_cadence(&mut self, cadence: Option<u8>) {
        let rules = self.settings.spiral;
        let in_erg = !self.in_gears()
            && self
                .engine
                .as_ref()
                .is_some_and(|e| e.target_watts().is_some());
        if !rules.enabled || !in_erg || self.latest.cadence.is_none() {
            self.end_spiral();
            return;
        }
        let cadence = cadence.unwrap_or(0);
        if self.spiral.active {
            if cadence >= rules.recover_rpm {
                self.spiral.seconds += 1;
                if self.spiral.seconds >= rules.recover_seconds {
                    self.end_spiral();
                }
            } else {
                self.spiral.seconds = 0;
            }
        } else if cadence < rules.below_rpm {
            self.spiral.seconds += 1;
            if self.spiral.seconds >= rules.below_seconds {
                self.spiral = SpiralWatch {
                    active: true,
                    seconds: 0,
                };
                self.say(
                    About::Spiral,
                    &format!(
                        "Cadence under {} rpm: ERG let go. Pedal at {} rpm or more to bring \
                         it back.",
                        rules.below_rpm, rules.recover_rpm
                    ),
                    false,
                );
            }
        } else {
            self.spiral.seconds = 0;
        }
    }

    fn end_spiral(&mut self) {
        if self.spiral.active {
            self.forget(About::Spiral);
        }
        self.spiral = SpiralWatch::default();
    }

    /// Countdown beeps in the last seconds of a timed step, and a beep on the change
    /// (not on a skip, which doesn't come through here).
    fn beep(&mut self, step_before: Option<usize>) {
        if !self.settings.interval_beeps {
            return;
        }
        let Some(engine) = self.engine.as_ref() else {
            return;
        };
        if self.current_step() != step_before {
            self.sounds.push(RideSound::Change);
        } else if engine
            .progress()
            .step_remaining_seconds
            .is_some_and(|left| (1..=COUNTDOWN_SECONDS).contains(&left))
        {
            self.sounds.push(RideSound::Countdown);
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
        self.last_hold = None;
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
        Some(self.engine.as_ref()?.progress().step_index)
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
        if let Some(engine) = self.engine.as_mut() {
            engine.pause();
        }
        if let Err(e) = self.recorder.pause() {
            tracing::debug!("Recorder not paused: {e}");
        }
    }

    fn start_clock(&mut self) {
        if let Some(engine) = self.engine.as_mut() {
            engine.resume();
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

/// Watts as the trainer takes them.
fn whole_watts(watts: f64) -> u16 {
    watts.round().clamp(0.0, f64::from(u16::MAX)) as u16
}

/// A control write in words, for the rider.
fn describe(write: ControlWrite) -> String {
    match write {
        ControlWrite::RequestControl => "the request for control".to_string(),
        ControlWrite::StartOrResume => "the start command".to_string(),
        ControlWrite::SetTargetPower(watts) => format!("the {watts} W target"),
        ControlWrite::SetTargetResistance(level) => {
            format!("the resistance level {}.{}", level / 10, level % 10)
        }
        ControlWrite::Reset => "the Reset that releases it".to_string(),
    }
}

#[cfg(test)]
#[path = "controller_tests.rs"]
mod tests;
