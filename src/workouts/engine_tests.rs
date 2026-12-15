//! Tests for the workout engine.

use super::*;
use crate::workouts::types::{Block, Power, PowerRange};

const FTP: u16 = 200;

fn watts(w: u16) -> Target {
    Target::Steady(Power::Watts(w))
}

fn started(workout: &Workout) -> WorkoutEngine {
    let mut engine = WorkoutEngine::new(workout, FTP).unwrap();
    engine.start();
    engine
}

/// The target after each of `seconds` ticks.
fn targets(engine: &mut WorkoutEngine, seconds: u32) -> Vec<Option<u16>> {
    (0..seconds)
        .map(|_| {
            engine.tick();
            engine.target_watts()
        })
        .collect()
}

#[test]
fn steps_follow_one_another_and_the_workout_completes() {
    let workout = Workout::from_steps(
        "W",
        vec![Step::seconds(3, watts(100)), Step::seconds(2, watts(100))],
    );
    let mut engine = started(&workout);
    assert_eq!(engine.target_watts(), Some(100));
    assert_eq!(engine.progress().step_remaining_seconds, Some(3));
    assert_eq!(engine.progress().remaining_seconds, 5);

    engine.tick();
    engine.tick();
    engine.tick();
    let progress = engine.progress();
    assert_eq!(progress.step_index, 1);
    assert_eq!(progress.step_elapsed_seconds, 0);
    assert_eq!(progress.remaining_seconds, 2);

    engine.tick();
    assert!(engine.take_events().is_empty());
    engine.tick();
    assert!(engine.is_complete());
    assert_eq!(engine.take_events(), [WorkoutEvent::Completed]);
    assert_eq!(engine.target_watts(), None);
    let progress = engine.progress();
    assert_eq!(progress.step_index, 2);
    assert_eq!(progress.remaining_seconds, 0);
    assert_eq!(progress.elapsed_seconds, 5);
    assert!(progress.complete);

    engine.tick();
    assert_eq!(
        engine.progress().elapsed_seconds,
        5,
        "nothing counts after the end"
    );
}

#[test]
fn a_new_step_is_reached_over_three_seconds_without_a_bounce() {
    let up = Workout::from_steps(
        "Up",
        vec![Step::seconds(2, watts(100)), Step::seconds(10, watts(200))],
    );
    let mut engine = started(&up);
    assert_eq!(
        targets(&mut engine, 5),
        [Some(100), Some(133), Some(167), Some(200), Some(200)]
    );

    let down = Workout::from_steps(
        "Down",
        vec![Step::seconds(1, watts(200)), Step::seconds(10, watts(110))],
    );
    let mut engine = started(&down);
    assert_eq!(
        targets(&mut engine, 4),
        [Some(170), Some(140), Some(110), Some(110)]
    );
}

#[test]
fn targets_in_percent_scale_with_ftp_and_decimals_count() {
    let workout = Workout::from_steps(
        "W",
        vec![Step::seconds(60, Target::Steady(Power::PercentFtp(62.5)))],
    );
    let mut engine = WorkoutEngine::new(&workout, 250).unwrap();
    engine.start();
    assert_eq!(engine.target_watts(), Some(156));
}

#[test]
fn a_ramp_moves_every_second() {
    let workout = Workout::from_steps(
        "W",
        vec![Step::seconds(
            4,
            Target::Ramp(PowerRange::PercentFtp(50.0, 100.0)),
        )],
    );
    let mut engine = started(&workout);
    assert_eq!(engine.target_watts(), Some(100));
    assert_eq!(targets(&mut engine, 3), [Some(125), Some(150), Some(175)]);
}

#[test]
fn a_band_holds_its_midpoint() {
    let workout = Workout::from_steps(
        "W",
        vec![Step::seconds(
            60,
            Target::Band(PowerRange::PercentFtp(88.0, 93.0)),
        )],
    );
    assert_eq!(started(&workout).target_watts(), Some(181));
}

#[test]
fn a_lap_step_lasts_until_it_is_skipped() {
    let workout = Workout::from_steps(
        "W",
        vec![Step::lap(watts(120)), Step::seconds(60, watts(200))],
    );
    let mut engine = started(&workout);
    for _ in 0..1000 {
        engine.tick();
    }
    let progress = engine.progress();
    assert_eq!(progress.step_index, 0);
    assert_eq!(progress.step_elapsed_seconds, 1000);
    assert_eq!(progress.step_remaining_seconds, None);
    assert_eq!(progress.remaining_seconds, 60, "the lap step adds nothing");
    assert_eq!(engine.target_watts(), Some(120));

    engine.skip().unwrap();
    assert_eq!(engine.progress().step_index, 1);
    assert_eq!(engine.progress().step_remaining_seconds, Some(60));
}

#[test]
fn a_free_ride_step_has_no_target_and_the_next_step_starts_at_its_own() {
    let workout = Workout::from_steps(
        "W",
        vec![
            Step::seconds(2, Target::FreeRide),
            Step::seconds(10, watts(180)),
        ],
    );
    let mut engine = started(&workout);
    assert!(engine.in_free_ride());
    assert_eq!(engine.target_watts(), None);
    assert_eq!(targets(&mut engine, 2), [None, Some(180)]);
    assert!(!engine.in_free_ride());
}

#[test]
fn repeats_are_ridden_in_full() {
    let workout = Workout::new(
        "W",
        vec![Block {
            name: Some("Main Set".to_string()),
            repeat: 2,
            steps: vec![Step::seconds(1, watts(300)), Step::seconds(1, watts(100))],
        }],
    );
    let mut engine = started(&workout);
    assert_eq!(engine.progress().steps, 4);
    for _ in 0..3 {
        engine.tick();
    }
    assert_eq!(engine.progress().step_index, 3);
    engine.tick();
    assert!(engine.is_complete());
}

#[test]
fn the_clock_runs_only_while_running() {
    let workout = Workout::from_steps("W", vec![Step::seconds(10, watts(100))]);
    let mut engine = WorkoutEngine::new(&workout, FTP).unwrap();
    assert_eq!(engine.target_watts(), None, "nothing before the start");
    engine.tick();
    assert_eq!(engine.progress().elapsed_seconds, 0);
    assert!(engine.skip().is_err());

    engine.start();
    engine.tick();
    engine.pause();
    assert_eq!(engine.status(), EngineStatus::Paused);
    engine.tick();
    engine.tick();
    assert_eq!(engine.progress().elapsed_seconds, 1);
    assert_eq!(
        engine.target_watts(),
        Some(100),
        "the step's target stays known"
    );
    engine.resume();
    engine.tick();
    assert_eq!(engine.progress().elapsed_seconds, 2);
}

#[test]
fn skip_works_while_paused_and_not_after_the_end() {
    let workout = Workout::from_steps(
        "W",
        vec![Step::seconds(10, watts(100)), Step::seconds(10, watts(100))],
    );
    let mut engine = started(&workout);
    engine.pause();
    engine.skip().unwrap();
    assert_eq!(engine.progress().step_index, 1);
    assert_eq!(engine.status(), EngineStatus::Paused);
    engine.skip().unwrap();
    assert!(engine.is_complete());
    assert!(engine.skip().is_err());
}

#[test]
fn a_workout_that_cant_be_ridden_is_refused() {
    let workout = Workout::from_steps("W", vec![]);
    assert_eq!(
        WorkoutEngine::new(&workout, FTP).unwrap_err().to_string(),
        "a block has no steps"
    );
}
