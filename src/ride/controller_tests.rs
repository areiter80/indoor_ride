//! Tests for the ride controller, with `FakeTrainer` and time passed in by hand.

use super::*;
use crate::trainer::FakeTrainer;
use crate::workouts::types::{Power, Step, Target};
use chrono::TimeZone;

const LOW: u16 = 50;

fn settings() -> RideSettings {
    RideSettings {
        ftp_watts: 200,
        low_target_watts: LOW,
        reconnect_ramp_seconds: 4,
    }
}

fn step(seconds: u32, watts: u16) -> Step {
    Step::seconds(seconds, Target::Steady(Power::Watts(watts)))
}

/// 10 s at 100 W, then 20 s at 200 W.
fn workout() -> Workout {
    Workout::from_steps("Test", vec![step(10, 100), step(20, 200)])
}

fn at(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn wall(seconds: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 14, 18, 0, 0).unwrap() + chrono::Duration::seconds(seconds)
}

fn started_erg() -> RideController<FakeTrainer> {
    let mut ride = RideController::new(FakeTrainer::new(), settings(), Some(workout())).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    ride
}

/// Tick once a second from `from` to `to` (inclusive).
fn ride_for(ride: &mut RideController<FakeTrainer>, from: u64, to: u64) {
    for s in from..=to {
        ride.on_measurement(
            at(s),
            Measurement {
                power_watts: Some(150),
                cadence_rpm: Some(90),
                heart_rate_bpm: Some(140),
                speed_kmh: Some(36.0),
            },
        );
        ride.tick(at(s));
    }
}

fn target(watts: u16, source: TargetSource) -> TrainerCommand {
    TrainerCommand::SetTargetPower { watts, source }
}

fn last_error(ride: &RideController<FakeTrainer>) -> String {
    ride.view(at(0))
        .messages
        .iter()
        .rev()
        .find(|m| m.is_error)
        .map(|m| m.text.clone())
        .unwrap_or_default()
}

#[test]
fn start_takes_control_then_sends_the_first_target() {
    let ride = started_erg();
    assert_eq!(
        ride.trainer().sent,
        [
            TrainerCommand::RequestControl,
            TrainerCommand::Start,
            target(100, TargetSource::Workout),
        ]
    );
    assert_eq!(ride.phase(), RidePhase::Riding);
}

#[test]
fn a_free_ride_never_sends_anything_to_the_trainer() {
    let mut ride = RideController::new(FakeTrainer::new(), settings(), None).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    ride_for(&mut ride, 1, 5);
    ride.pause().unwrap();
    ride.resume(at(6)).unwrap();
    let finished = ride.end(wall(6)).unwrap();

    assert!(ride.trainer().sent.is_empty());
    assert_eq!(finished.samples.len(), 5);
    assert_eq!(finished.workout_name, None);
    assert_eq!(finished.samples[0].target_power, None);
}

#[test]
fn targets_follow_the_workout_and_are_sent_only_when_they_change() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 20);

    let targets = ride.trainer().sent_targets();
    assert_eq!(targets.first(), Some(&100));
    assert_eq!(targets.last(), Some(&200));
    assert!(targets.windows(2).all(|w| w[0] < w[1]), "{targets:?}");
    assert_eq!(ride.view(at(20)).elapsed_seconds, 20);
}

#[test]
fn pause_sends_the_low_target_and_stops_the_clock() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 3);
    ride.pause().unwrap();
    assert_eq!(
        ride.trainer().sent.last(),
        Some(&target(LOW, TargetSource::Generated))
    );

    ride_for(&mut ride, 4, 30);
    assert_eq!(ride.view(at(30)).elapsed_seconds, 3);
    assert_eq!(ride.trainer().target(), Some(LOW));

    ride.resume(at(30)).unwrap();
    assert_eq!(
        ride.trainer().sent.last(),
        Some(&target(100, TargetSource::Workout))
    );
    ride_for(&mut ride, 31, 32);
    assert_eq!(ride.view(at(32)).elapsed_seconds, 5);
}

#[test]
fn pauses_and_gaps_are_kept_as_clock_stops_for_the_saved_file() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 3);
    ride.pause().unwrap();
    ride_for(&mut ride, 4, 30);
    ride.resume(at(30)).unwrap();
    ride_for(&mut ride, 31, 32);
    ride.tick(at(600)); // the computer slept
    ride.tick(at(601));
    let finished = ride.end(wall(601)).unwrap();

    assert_eq!(finished.samples.len(), 6);
    assert_eq!(
        finished.clock_stops,
        [
            ClockStop {
                after_seconds: 3,
                seconds: 27,
            },
            ClockStop {
                after_seconds: 5,
                seconds: 568,
            },
        ]
    );
    let times: Vec<u32> = finished
        .samples
        .iter()
        .map(|s| crate::recording::seconds_since_start(s.elapsed_seconds, &finished.clock_stops))
        .collect();
    assert_eq!(times, [1, 2, 3, 31, 32, 601]);
}

#[test]
fn laps_end_where_each_step_ended_as_ridden() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 12);
    let finished = ride.end(wall(12)).unwrap();
    // 10 s at 100 W (samples 1 to 10), then on the way to 200 W.
    assert_eq!(finished.lap_ends, [10]);
    assert_eq!(finished.samples[9].target_power, Some(100));
    assert!(finished.samples[10].target_power > Some(100));
}

#[test]
fn a_skipped_step_ends_its_lap_at_the_skip() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 5);
    ride.skip_step().unwrap();
    // The 20 s step, then 3 s after the workout ended.
    ride_for(&mut ride, 6, 28);
    let finished = ride.end(wall(28)).unwrap();

    assert_eq!(finished.lap_ends, [5, 25]);
    let targets = |from: usize, to: usize| -> Vec<Option<u16>> {
        finished.samples[from - 1..to]
            .iter()
            .map(|s| s.target_power)
            .collect()
    };
    assert!(targets(1, 5).iter().all(|t| *t == Some(100)));
    // The engine eases into the new step's 200 W over a few seconds.
    let second_step = targets(6, 25);
    assert!(
        second_step.iter().all(|t| *t > Some(100)),
        "{second_step:?}"
    );
    assert_eq!(second_step.last(), Some(&Some(200)));
    assert!(targets(26, 28).iter().all(|t| *t == Some(LOW)));
}

#[test]
fn a_ride_without_stops_has_none() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 12);
    assert!(ride.end(wall(12)).unwrap().clock_stops.is_empty());
}

#[test]
fn end_sends_the_low_target_then_reset_and_returns_the_ride() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 12);
    let finished = ride.end(wall(12)).unwrap();

    let sent = &ride.trainer().sent;
    assert_eq!(
        sent[sent.len() - 2..],
        [target(LOW, TargetSource::Generated), TrainerCommand::Reset]
    );
    assert!(!ride.trainer().has_control());
    assert_eq!(ride.phase(), RidePhase::Ended);
    assert_eq!(finished.samples.len(), 12);
    assert_eq!(finished.workout_name.as_deref(), Some("Test"));
    assert_eq!(finished.ride.started_at, wall(0));
    assert_eq!(finished.ride.ended_at, Some(wall(12)));
    assert_eq!(finished.samples[0].power_watts, Some(150));
    assert_eq!(finished.samples[0].target_power, Some(100));
    assert!((finished.samples[11].distance_meters - 120.0).abs() < 1e-6);

    // Ending twice does nothing more.
    let count = ride.trainer().sent.len();
    assert!(ride.end(wall(13)).is_none());
    assert_eq!(ride.trainer().sent.len(), count);
}

#[test]
fn a_lost_link_stops_the_clock_tells_the_rider_and_sends_nothing() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 3);
    ride.trainer_mut().drop_link();
    ride.trainer_mut().clear_sent();
    ride_for(&mut ride, 4, 20);

    assert_eq!(ride.phase(), RidePhase::LinkLost);
    assert_eq!(ride.view(at(20)).elapsed_seconds, 3);
    assert!(ride.trainer().sent.is_empty());
    assert!(last_error(&ride).contains("Lost the connection"));
}

#[test]
fn a_reconnect_takes_control_starts_low_and_ramps_up() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 15); // in the 200 W step
    ride.trainer_mut().drop_link();
    ride_for(&mut ride, 16, 20);
    ride.trainer_mut().clear_sent();
    ride.trainer_mut().restore_link();
    ride.tick(at(21));

    assert_eq!(
        ride.trainer().sent,
        [
            TrainerCommand::RequestControl,
            TrainerCommand::Start,
            target(LOW, TargetSource::Generated),
        ]
    );
    assert_eq!(ride.phase(), RidePhase::Riding);
    assert!(ride.view(at(21)).ramping);

    ride_for(&mut ride, 22, 30);
    let sent = &ride.trainer().sent;
    let ramp: Vec<u16> = ride.trainer().sent_targets();
    assert!(ramp.windows(2).all(|w| w[0] < w[1]), "{ramp:?}");
    assert_eq!(ramp.last(), Some(&200));
    // Every ramp step is made up by the app; the end is the workout's own target.
    assert!(sent[2..sent.len() - 1].iter().all(|c| matches!(
        c,
        TrainerCommand::SetTargetPower {
            source: TargetSource::Generated,
            ..
        }
    )));
    assert_eq!(sent.last(), Some(&target(200, TargetSource::Workout)));
    assert!(!ride.view(at(30)).ramping);
    // The clock ran again after the reconnect, not during the outage.
    assert_eq!(ride.view(at(30)).elapsed_seconds, 15 + 9);
}

#[test]
fn a_link_lost_while_paused_comes_back_paused() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 3);
    ride.pause().unwrap();
    ride.trainer_mut().drop_link();
    ride.tick(at(4));
    ride.trainer_mut().clear_sent();
    ride.trainer_mut().restore_link();
    ride.tick(at(5));

    assert_eq!(ride.phase(), RidePhase::Paused);
    assert_eq!(
        ride.trainer().sent,
        [
            TrainerCommand::RequestControl,
            TrainerCommand::Start,
            target(LOW, TargetSource::Generated),
        ]
    );
}

#[test]
fn losing_control_pauses_and_resume_takes_it_back() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 3);
    ride.trainer_mut().take_control_away();
    ride.trainer_mut().clear_sent();
    ride_for(&mut ride, 4, 8);

    assert_eq!(ride.phase(), RidePhase::Paused);
    assert_eq!(ride.view(at(8)).elapsed_seconds, 3);
    // No target without control: it would take the trainer back from the other app.
    assert!(ride.trainer().sent.is_empty());
    assert!(last_error(&ride).contains("took control away"));

    ride.resume(at(8)).unwrap();
    assert_eq!(
        ride.trainer().sent,
        [
            TrainerCommand::RequestControl,
            TrainerCommand::Start,
            target(100, TargetSource::Workout),
        ]
    );
}

/// The rider saw the lost-connection message stay red after the KICKR reconnected.
#[test]
fn a_problems_message_goes_once_the_problem_is_over() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 3);
    ride.trainer_mut().drop_link();
    ride_for(&mut ride, 4, 6);
    assert!(last_error(&ride).contains("Lost the connection"));

    ride.trainer_mut().restore_link();
    ride_for(&mut ride, 7, 8);
    let messages = ride.view(at(8)).messages;
    assert!(!messages.iter().any(|m| m.is_error), "{messages:?}");
    assert!(
        messages.iter().any(|m| m.text.contains("connected again")),
        "{messages:?}"
    );

    ride.trainer_mut().take_control_away();
    ride_for(&mut ride, 9, 10);
    assert!(last_error(&ride).contains("took control away"));
    ride.resume(at(10)).unwrap();
    ride_for(&mut ride, 11, 12);
    let messages = ride.view(at(12)).messages;
    assert!(!messages.iter().any(|m| m.is_error), "{messages:?}");
}

#[test]
fn a_failed_write_stays_shown_until_dismissed() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 5);
    ride.trainer_mut().fail_next("the trainer did not answer");
    ride.pause().unwrap(); // the low target fails
    ride.resume(at(6)).unwrap();
    ride_for(&mut ride, 6, 10); // later targets get through
    assert!(last_error(&ride).contains("did not answer"));

    ride.dismiss_messages();
    assert!(ride.view(at(10)).messages.is_empty());
}

#[test]
fn a_failed_target_is_shown_and_sent_again() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 5);
    ride.trainer_mut().fail_next("the trainer did not answer");
    ride.pause().unwrap(); // the low target fails
    ride.tick(at(6));
    assert!(last_error(&ride).contains("the 50 W target"));
    assert!(last_error(&ride).contains("did not answer"));
    ride.tick(at(7));

    let sent = &ride.trainer().sent;
    assert_eq!(
        sent[sent.len() - 2..],
        [
            target(LOW, TargetSource::Generated),
            target(LOW, TargetSource::Generated)
        ]
    );
    assert_eq!(ride.trainer().target(), Some(LOW));
}

#[test]
fn a_failure_that_repeats_every_tick_is_shown_once() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 5);
    for s in 6..=9 {
        ride.trainer_mut().fail_next("the trainer did not answer");
        ride.pause().ok();
        ride.tick(at(s));
        ride.resume(at(s)).ok();
    }
    let errors = ride
        .view(at(9))
        .messages
        .iter()
        .filter(|m| m.is_error)
        .count();
    assert_eq!(errors, 1);
}

#[test]
fn ending_while_the_link_is_lost_sends_nothing_but_keeps_the_ride() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 4);
    ride.trainer_mut().drop_link();
    ride.tick(at(5));
    ride.trainer_mut().clear_sent();

    let finished = ride.end(wall(5)).unwrap();
    assert!(ride.trainer().sent.is_empty());
    assert_eq!(finished.samples.len(), 4);
}

#[test]
fn a_finished_workout_holds_the_low_target() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 35);

    let view = ride.view(at(35));
    assert!(view.workout.unwrap().complete);
    assert_eq!(
        ride.trainer().sent.last(),
        Some(&target(LOW, TargetSource::Generated))
    );
    assert!(view
        .messages
        .iter()
        .any(|m| m.text.contains("Workout complete")));
    // Still recording until the rider ends it.
    assert_eq!(view.elapsed_seconds, 35);
}

#[test]
fn skip_moves_to_the_next_step() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 2);
    ride.skip_step().unwrap();
    ride_for(&mut ride, 3, 8);
    assert_eq!(ride.trainer().sent_targets().last(), Some(&200));
    assert_eq!(ride.view(at(8)).workout.unwrap().step, 2);
}

#[test]
fn stale_readings_are_neither_shown_nor_recorded() {
    let mut ride = RideController::new(FakeTrainer::new(), settings(), None).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    ride.on_measurement(
        at(0),
        Measurement {
            heart_rate_bpm: Some(120),
            ..Measurement::default()
        },
    );
    for s in 1..=6 {
        ride.tick(at(s));
    }
    let finished = ride.end(wall(6)).unwrap();
    let hr: Vec<Option<u8>> = finished.samples.iter().map(|s| s.heart_rate_bpm).collect();
    assert_eq!(
        hr,
        [Some(120), Some(120), Some(120), None, None, None],
        "readings older than 3 s are dropped"
    );
    assert_eq!(ride.view(at(6)).current.heart_rate_bpm, None);
}

#[test]
fn a_long_gap_between_ticks_is_not_counted() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 2);
    ride.tick(at(600)); // the computer slept
    assert_eq!(ride.view(at(600)).elapsed_seconds, 2);
    ride.tick(at(601));
    assert_eq!(ride.view(at(601)).elapsed_seconds, 3);
}

#[test]
fn ending_before_any_second_was_recorded_gives_no_ride() {
    let mut ride = started_erg();
    assert!(ride.end(wall(0)).is_none());
    let sent = &ride.trainer().sent;
    assert_eq!(sent.last(), Some(&TrainerCommand::Reset));
}

#[test]
fn commands_in_the_wrong_phase_are_refused() {
    let mut ride = started_erg();
    assert_eq!(
        ride.start(at(0), wall(0)),
        Err(RideError::WrongPhase("start"))
    );
    assert_eq!(ride.resume(at(0)), Err(RideError::WrongPhase("resume")));
    ride.pause().unwrap();
    assert_eq!(ride.pause(), Err(RideError::WrongPhase("pause")));
}

#[test]
fn a_step_down_ramps_down_without_a_bounce() {
    let down = Workout::from_steps("Down", vec![step(10, 200), step(10, 100)]);
    let mut ride = RideController::new(FakeTrainer::new(), settings(), Some(down)).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    ride_for(&mut ride, 1, 16);

    let targets = ride.trainer().sent_targets();
    assert_eq!(targets.first(), Some(&200));
    assert_eq!(targets.last(), Some(&100));
    assert!(targets.windows(2).all(|w| w[0] > w[1]), "{targets:?}");
}

#[test]
fn a_lap_step_holds_its_target_until_the_rider_skips_it() {
    let lap = Workout::from_steps(
        "Lap",
        vec![Step::lap(Target::Steady(Power::Watts(120))), step(10, 180)],
    );
    let mut ride = RideController::new(FakeTrainer::new(), settings(), Some(lap)).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    ride_for(&mut ride, 1, 300);

    let progress = ride.view(at(300)).workout.unwrap();
    assert_eq!(progress.step, 1);
    assert_eq!(progress.step_remaining_seconds, None);
    assert_eq!(progress.step_elapsed_seconds, 300);
    assert_eq!(progress.remaining_seconds, 10);
    assert_eq!(ride.trainer().sent_targets(), [120]);

    ride.skip_step().unwrap();
    ride_for(&mut ride, 301, 305);
    assert_eq!(ride.trainer().sent_targets().last(), Some(&180));
    let finished = ride.end(wall(305)).unwrap();
    assert_eq!(finished.lap_ends, [300]);
}

#[test]
fn a_free_ride_step_holds_the_low_target_then_the_next_step_takes_over() {
    let free = Workout::from_steps(
        "Free",
        vec![Step::seconds(5, Target::FreeRide), step(10, 180)],
    );
    let mut ride = RideController::new(FakeTrainer::new(), settings(), Some(free)).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    assert_eq!(
        ride.trainer().sent.last(),
        Some(&target(LOW, TargetSource::Generated)),
        "until resistance mode exists, a free ride holds the low target"
    );
    assert!(ride.view(at(0)).workout.unwrap().free_ride);

    ride_for(&mut ride, 1, 6);
    assert_eq!(
        ride.trainer().sent.last(),
        Some(&target(180, TargetSource::Workout))
    );
    assert!(!ride.view(at(6)).workout.unwrap().free_ride);
}

#[test]
fn the_steps_cues_are_shown_with_it() {
    let mut first = step(5, 100);
    first.cues = vec!["Spin easy".to_string()];
    let cued = Workout::from_steps("Cued", vec![first, step(5, 150)]);
    let mut ride = RideController::new(FakeTrainer::new(), settings(), Some(cued)).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    assert_eq!(ride.view(at(0)).workout.unwrap().cues, ["Spin easy"]);
    ride_for(&mut ride, 1, 5);
    assert!(ride.view(at(5)).workout.unwrap().cues.is_empty());
}
