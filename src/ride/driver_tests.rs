//! Tests for the ride driver, with a shared `FakeTrainer` and tokio's paused clock.

use std::sync::{Arc, Mutex};

use super::*;
use crate::ride::controller::{PedalRules, RidePhase, RideSettings, SpiralRules, TrainerHold};
use crate::ride::plan::{gear_rules, heart_rate_rules};
use crate::ride::RideSound;
use crate::storage::settings::Settings;
use crate::trainer::{FakeTrainer, TargetSource, TrainerCommand, TrainerEvent};
use crate::workouts::types::{Power, Step, Target, Workout};

const LOW: u16 = 50;

/// A `FakeTrainer` the test can look at while the driver owns it.
#[derive(Clone, Default)]
struct SharedTrainer(Arc<Mutex<FakeTrainer>>);

impl SharedTrainer {
    fn sent(&self) -> Vec<TrainerCommand> {
        self.0.lock().unwrap().sent.clone()
    }
}

impl Trainer for SharedTrainer {
    fn send(&mut self, command: TrainerCommand) {
        self.0.lock().unwrap().send(command);
    }

    fn poll_events(&mut self) -> Vec<TrainerEvent> {
        self.0.lock().unwrap().poll_events()
    }
}

fn workout() -> Workout {
    let step = |seconds, watts| Step::seconds(seconds, Target::Steady(Power::Watts(watts)));
    Workout::from_steps("Test", vec![step(60, 150), step(60, 200)])
}

fn ride(trainer: &SharedTrainer) -> (RideHandle, broadcast::Sender<SensorReading>) {
    ride_with_sounds(trainer, Box::new(|_| {}))
}

fn ride_with_sounds(
    trainer: &SharedTrainer,
    sounds: SoundSink,
) -> (RideHandle, broadcast::Sender<SensorReading>) {
    let settings = RideSettings {
        ftp_watts: 200,
        low_target_watts: LOW,
        steady_max_watts: 300,
        reconnect_ramp_seconds: 4,
        return_ramp_seconds: 4,
        spiral: SpiralRules {
            enabled: true,
            below_rpm: 60,
            below_seconds: 3,
            recover_rpm: 70,
            recover_seconds: 2,
            resistance_percent: 10,
        },
        pedaling: PedalRules::OFF,
        gears: gear_rules(&Settings::default()),
        heart_rate: heart_rate_rules(&Settings::default()),
        interval_beeps: true,
    };
    let controller = RideController::new(trainer.clone(), settings, Some(workout())).unwrap();
    let (readings, receiver) = broadcast::channel(16);
    (start(controller, receiver, sounds).unwrap(), readings)
}

fn power(watts: u16) -> SensorReading {
    SensorReading {
        sensor_id: uuid::Uuid::nil(),
        timestamp: std::time::Instant::now(),
        power_watts: Some(watts),
        cadence_rpm: Some(90),
        heart_rate_bpm: None,
        speed_kmh: Some(30.0),
        distance_delta_m: None,
    }
}

fn low_then_reset() -> [TrainerCommand; 2] {
    [
        TrainerCommand::SetTargetPower {
            watts: LOW,
            source: TargetSource::Generated,
        },
        TrainerCommand::Reset,
    ]
}

#[tokio::test(start_paused = true)]
async fn the_clock_runs_without_anyone_drawing_the_screen() {
    let trainer = SharedTrainer::default();
    let (handle, _readings) = ride(&trainer);

    time::sleep(Duration::from_millis(10_100)).await;

    let view = handle.view();
    assert_eq!(view.phase, RidePhase::Riding);
    assert_eq!(view.elapsed_seconds, 10);
    assert_eq!(view.hold, Some(TrainerHold::Power(150)));
    assert_eq!(
        trainer.sent()[..2],
        [TrainerCommand::RequestControl, TrainerCommand::Start]
    );
}

#[tokio::test(start_paused = true)]
async fn readings_reach_the_ride() {
    let trainer = SharedTrainer::default();
    let (handle, readings) = ride(&trainer);

    readings.send(power(180)).unwrap();
    time::sleep(Duration::from_millis(500)).await;

    assert_eq!(handle.view().current.power_watts, Some(180));
    assert_eq!(handle.view().current.cadence_rpm, Some(90));
}

#[tokio::test(start_paused = true)]
async fn pause_resume_and_skip_reach_the_controller() {
    let trainer = SharedTrainer::default();
    let (handle, _readings) = ride(&trainer);
    time::sleep(Duration::from_millis(3_100)).await;

    handle.request(RideRequest::Pause);
    time::sleep(Duration::from_secs(5)).await;
    let paused = handle.view();
    assert_eq!(paused.phase, RidePhase::Paused);
    assert_eq!(paused.hold, Some(TrainerHold::Power(LOW)));
    assert_eq!(paused.elapsed_seconds, 3, "the clock stops while paused");

    handle.request(RideRequest::Resume);
    handle.request(RideRequest::SkipStep);
    time::sleep(Duration::from_millis(500)).await;
    let view = handle.view();
    assert_eq!(view.phase, RidePhase::Riding);
    assert_eq!(view.workout.map(|w| w.step), Some(2));
}

#[tokio::test(start_paused = true)]
async fn intensity_shifting_and_mode_switches_reach_the_controller() {
    let trainer = SharedTrainer::default();
    let (handle, _readings) = ride(&trainer);
    time::sleep(Duration::from_millis(1_100)).await;

    handle.request(RideRequest::ChangeIntensity(10));
    time::sleep(Duration::from_millis(300)).await;
    assert_eq!(handle.view().intensity_percent, 110);
    assert_eq!(handle.view().hold, Some(TrainerHold::Power(165)));

    handle.request(RideRequest::SwitchMode);
    handle.request(RideRequest::ShiftUp);
    handle.request(RideRequest::ShiftUp);
    handle.request(RideRequest::ShiftDown);
    handle.request(RideRequest::GradeUp);
    handle.request(RideRequest::GradeUp);
    handle.request(RideRequest::GradeDown);
    time::sleep(Duration::from_millis(300)).await;
    let view = handle.view();
    assert!(view.gears_mode);
    let gears = view.gears.expect("riding in gears");
    assert_eq!((gears.gear, gears.gears), (11, 22));
    assert_eq!(gears.grade_percent, 0.5);
}

#[tokio::test(start_paused = true)]
async fn the_rides_sounds_reach_the_sink() {
    let trainer = SharedTrainer::default();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let sink = heard.clone();
    let (_handle, _readings) = ride_with_sounds(
        &trainer,
        Box::new(move |sound| sink.lock().unwrap().push(sound)),
    );

    time::sleep(Duration::from_millis(60_100)).await;
    assert_eq!(
        *heard.lock().unwrap(),
        [
            RideSound::Countdown,
            RideSound::Countdown,
            RideSound::Countdown,
            RideSound::Change
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn ending_hands_back_the_ride_and_releases_the_trainer() {
    let trainer = SharedTrainer::default();
    let (mut handle, readings) = ride(&trainer);
    readings.send(power(150)).unwrap();
    time::sleep(Duration::from_millis(5_100)).await;
    assert!(handle.take_finished().is_none());

    handle.end();
    time::sleep(Duration::from_millis(500)).await;

    let finished = handle.take_finished().expect("ended").expect("recorded");
    assert_eq!(finished.samples.len(), 5);
    assert_eq!(finished.workout_name.as_deref(), Some("Test"));
    assert_eq!(handle.view().phase, RidePhase::Ended);
    let sent = trainer.sent();
    assert_eq!(sent[sent.len() - 2..], low_then_reset());
    assert!(handle.take_finished().is_none(), "taken once");

    // The driver stops a little later.
    assert!(handle.is_running());
    time::sleep(AFTER_END + Duration::from_secs(1)).await;
    assert!(!handle.is_running());
}

#[tokio::test(start_paused = true)]
async fn a_ride_the_app_lets_go_of_is_ended() {
    let trainer = SharedTrainer::default();
    let (handle, _readings) = ride(&trainer);
    time::sleep(Duration::from_secs(2)).await;

    drop(handle);
    time::sleep(Duration::from_secs(1)).await;

    let sent = trainer.sent();
    assert_eq!(sent[sent.len() - 2..], low_then_reset());
}

#[tokio::test(start_paused = true)]
async fn end_and_wait_returns_the_ride() {
    let trainer = SharedTrainer::default();
    let (handle, _readings) = ride(&trainer);
    time::sleep(Duration::from_millis(2_100)).await;

    let finished = handle.end_and_wait().await.expect("recorded");
    assert_eq!(finished.ride.duration_seconds, 2);
}
