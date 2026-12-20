//! Tests for the ride controller, with `FakeTrainer` and time passed in by hand.

use super::*;
use crate::gearing::Drivetrain;
use crate::trainer::FakeTrainer;
use crate::workouts::types::{Power, PowerRange, Step, Target};
use chrono::TimeZone;

const LOW: u16 = 50;

const STEADY_MAX: u16 = 300;

/// Spiral protection off: these tests ride at 90 rpm or send no cadence at all.
fn settings() -> RideSettings {
    RideSettings {
        ftp_watts: 200,
        low_target_watts: LOW,
        steady_max_watts: STEADY_MAX,
        reconnect_ramp_seconds: 4,
        return_ramp_seconds: 4,
        spiral: SpiralRules {
            enabled: false,
            below_rpm: 60,
            below_seconds: 3,
            recover_rpm: 70,
            recover_seconds: 2,
            resistance_percent: 10,
        },
        pedaling: PedalRules::OFF,
        gears: GearRules {
            // Gear 1 is 50x25, 2 is 50x20, 3 is 50x15.
            drivetrain: Drivetrain::new(&[50], &[15, 20, 25], 2100).unwrap(),
            start_gear: 1,
            mass_kg: 80.0,
            rolling_resistance: 0.004,
            air_drag_kg_per_m: 0.5,
            grade_step_percent: 0.5,
            max_grade_percent: 2.0,
            max_change_watts_per_second: 20.0,
        },
        heart_rate: HeartRateRules {
            start_watts: 110,
            min_watts: 80,
            max_watts: 200,
            adjust_seconds: 10,
            step_watts: 5,
            deadband_bpm: 2,
            no_heart_rate_seconds: 5,
        },
        interval_beeps: false,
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

    // Once the ride ends, the invitation to end it goes.
    ride.end(wall(35)).unwrap();
    assert!(!ride
        .view(at(35))
        .messages
        .iter()
        .any(|m| m.text.contains("Workout complete")));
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
fn a_free_ride_step_is_ridden_in_gears_then_erg_ramps_up_from_the_riders_power() {
    let free = Workout::from_steps(
        "Free",
        vec![Step::seconds(5, Target::FreeRide), step(10, 180)],
    );
    let mut ride = RideController::new(FakeTrainer::new(), settings(), Some(free)).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    // No power reading yet: the gears start from the low target.
    assert_eq!(
        ride.trainer().sent.last(),
        Some(&target(LOW, TargetSource::Generated))
    );
    let view = ride.view(at(0));
    assert!(view.workout.unwrap().free_ride);
    assert_eq!(view.gears.map(|g| (g.gear, g.gears)), Some((1, 3)));

    // Gear 1 at 90 rpm wants 82 W, reached at 20 W/s. The rider makes 150 W when the
    // step ends; ERG ramps from there to 180 W over 4 s.
    ride_for(&mut ride, 1, 10);
    assert_eq!(
        ride.trainer().sent[3..],
        [
            target(70, TargetSource::Generated),
            target(82, TargetSource::Generated),
            target(150, TargetSource::Generated),
            target(157, TargetSource::Generated),
            target(165, TargetSource::Generated),
            target(172, TargetSource::Generated),
            target(180, TargetSource::Workout),
        ]
    );
    let view = ride.view(at(10));
    assert!(!view.workout.unwrap().free_ride);
    assert_eq!(view.gears, None);
    assert!(ride.trainer().sent_resistances().is_empty());
}

/// A one-hour free-ride step, as a gear ride has, ridden at 90 rpm until the gears hold
/// gear 1's 82 W.
fn riding_in_gears() -> RideController<FakeTrainer> {
    let gears = Workout::from_steps("Gears", vec![Step::seconds(3600, Target::FreeRide)]);
    let mut ride = RideController::new(FakeTrainer::new(), settings(), Some(gears)).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    ride_at(&mut ride, 1, 3, 80, Some(90));
    assert_eq!(ride.trainer().target(), Some(82));
    ride.trainer_mut().clear_sent();
    ride
}

#[test]
fn a_shift_applies_at_once_and_stops_at_the_steady_max() {
    let mut ride = riding_in_gears();
    ride.shift(true).unwrap();
    assert_eq!(ride.trainer().target(), Some(147), "50x20 at 90 rpm");
    let view = ride.view(at(3));
    let gears = view.gears.unwrap();
    assert_eq!((gears.gear, gears.gears), (2, 3));
    assert!(
        (gears.speed_kmh - 28.35).abs() < 0.01,
        "{}",
        gears.speed_kmh
    );
    assert_eq!(view.hold, Some(TrainerHold::Power(147)));

    // 50x15 at 90 rpm wants 322 W: the steady max is the limit.
    ride.shift(true).unwrap();
    assert_eq!(ride.trainer().target(), Some(STEADY_MAX));
    ride.shift(true).unwrap();
    assert_eq!(
        ride.view(at(3)).gears.unwrap().gear,
        3,
        "no gear above the top"
    );
    // An easier gear is felt at once, not after the limit counts down from 322 W.
    ride_at(&mut ride, 4, 5, 300, Some(90));
    ride.shift(false).unwrap();
    assert_eq!(ride.trainer().target(), Some(147));
    ride.shift(false).unwrap();
    ride.shift(false).unwrap();
    assert_eq!(
        ride.view(at(5)).gears.unwrap().gear,
        1,
        "no gear below the bottom"
    );
    assert_eq!(
        ride.trainer().sent,
        [
            target(147, TargetSource::Generated),
            target(STEADY_MAX, TargetSource::Generated),
            target(147, TargetSource::Generated),
            target(82, TargetSource::Generated),
        ],
        "every gear target is the app's, so the filter caps it at the steady max"
    );
}

#[test]
fn cadence_changes_and_the_grade_move_the_power_within_the_change_limit() {
    let mut ride = riding_in_gears();
    // A surge to 120 rpm wants 175 W; the power climbs 20 W a second.
    ride_at(&mut ride, 4, 9, 100, Some(120));
    assert_eq!(ride.trainer().sent_targets(), [102, 122, 142, 162, 175]);

    // Coasting: no cadence wants nothing, so the power falls to the trainer's least.
    ride.trainer_mut().clear_sent();
    ride_at(&mut ride, 10, 20, 0, Some(0));
    assert_eq!(ride.trainer().target(), Some(0));
    let view = ride.view(at(20));
    assert_eq!(view.gears.unwrap().speed_kmh, 0.0);

    // Two grade steps up: 1% at 90 rpm in gear 1 wants 132 W.
    ride.trainer_mut().clear_sent();
    ride.change_grade(true).unwrap();
    ride.change_grade(true).unwrap();
    assert_eq!(ride.view(at(20)).gears.unwrap().grade_percent, 1.0);
    assert!(
        ride.trainer().sent.is_empty(),
        "the grade waits for the next second"
    );
    ride_at(&mut ride, 21, 28, 100, Some(90));
    assert_eq!(
        ride.trainer().sent_targets(),
        [20, 40, 60, 80, 100, 120, 132]
    );

    // The grade stops at the limit either way.
    for _ in 0..10 {
        ride.change_grade(true).unwrap();
    }
    assert_eq!(ride.view(at(28)).gears.unwrap().grade_percent, 2.0);
    for _ in 0..10 {
        ride.change_grade(false).unwrap();
    }
    assert_eq!(ride.view(at(28)).gears.unwrap().grade_percent, -2.0);
    for _ in 0..4 {
        ride.change_grade(true).unwrap();
    }
    assert_eq!(ride.view(at(28)).gears.unwrap().grade_percent, 0.0);
}

#[test]
fn in_gears_the_virtual_speed_is_recorded_and_no_target() {
    let mut ride = riding_in_gears();
    ride_at(&mut ride, 4, 13, 82, Some(90));
    let finished = ride.end(wall(13)).unwrap();
    let last = finished.samples.last().unwrap();
    // 22.68 km/h, not the 30 km/h the trainer reports.
    assert!(
        (last.speed_kmh.unwrap() - 22.68).abs() < 0.01,
        "{:?}",
        last.speed_kmh
    );
    assert_eq!(last.target_power, None);
    // Ten seconds at 6.3 m/s since the 3 seconds that brought the gears up to speed.
    let first = &finished.samples[2];
    let ridden = last.distance_meters - first.distance_meters;
    assert!((ridden - 10.0 * 22.68 / 3.6).abs() < 0.1, "{ridden}");
}

#[test]
fn pause_end_and_a_reconnect_in_gears_fail_safe() {
    let mut ride = riding_in_gears();
    ride.pause().unwrap();
    assert_eq!(ride.trainer().target(), Some(LOW));
    assert!(
        ride.shift(true).is_ok(),
        "the rider can pick the gear to start in"
    );
    ride.resume(at(4)).unwrap();
    // From the power the rider made, then on to gear 2's power.
    assert_eq!(ride.trainer().target(), Some(80));
    ride_at(&mut ride, 5, 9, 100, Some(90));
    assert_eq!(ride.trainer().target(), Some(147));

    // A reconnect starts from the low target, as ERG does.
    ride.trainer_mut().drop_link();
    ride_at(&mut ride, 10, 11, 0, Some(90));
    ride.trainer_mut().restore_link();
    ride.trainer_mut().clear_sent();
    ride_at(&mut ride, 12, 15, 150, Some(90));
    assert_eq!(
        ride.trainer().sent,
        [
            TrainerCommand::RequestControl,
            TrainerCommand::Start,
            target(LOW, TargetSource::Generated),
            target(70, TargetSource::Generated),
            target(90, TargetSource::Generated),
            target(110, TargetSource::Generated),
        ]
    );

    ride.trainer_mut().clear_sent();
    ride.end(wall(15)).unwrap();
    assert_eq!(
        ride.trainer().sent,
        [target(LOW, TargetSource::Generated), TrainerCommand::Reset]
    );
}

/// Ride from `from` to `to` (inclusive) making `watts` at `cadence` (None: no cadence
/// sent).
fn ride_at(
    ride: &mut RideController<FakeTrainer>,
    from: u64,
    to: u64,
    watts: u16,
    cadence: Option<u8>,
) {
    for s in from..=to {
        ride.on_measurement(
            at(s),
            Measurement {
                power_watts: Some(watts),
                cadence_rpm: cadence,
                heart_rate_bpm: None,
                speed_kmh: Some(30.0),
            },
        );
        ride.tick(at(s));
    }
}

fn spiral_settings() -> RideSettings {
    let mut settings = settings();
    settings.spiral.enabled = true;
    settings
}

/// One 60-second step at 200 W.
fn started_at_200(settings: RideSettings) -> RideController<FakeTrainer> {
    let workout = Workout::from_steps("200", vec![step(60, 200)]);
    let mut ride = RideController::new(FakeTrainer::new(), settings, Some(workout)).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    ride
}

#[test]
fn spiral_protection_lets_go_after_3_low_seconds_and_ramps_back_after_recovery() {
    let mut ride = started_at_200(spiral_settings());
    ride_at(&mut ride, 1, 2, 200, Some(90));
    // Two low seconds, then one at 60 rpm (not below it): the count starts again.
    ride_at(&mut ride, 3, 4, 150, Some(45));
    ride_at(&mut ride, 5, 5, 150, Some(60));
    ride_at(&mut ride, 6, 7, 120, Some(40));
    assert_eq!(ride.trainer().resistance(), None);
    assert!(!ride.view(at(7)).spiral);

    ride_at(&mut ride, 8, 8, 120, Some(40));
    assert_eq!(ride.trainer().resistance(), Some(10));
    let view = ride.view(at(8));
    assert!(view.spiral);
    assert_eq!(view.hold, Some(TrainerHold::Resistance(10)));
    let message = view.messages.last().unwrap();
    assert!(!message.is_error);
    assert!(message.text.contains("under 60 rpm"), "{}", message.text);

    // One second at 75 rpm, a dip, then two in a row: ERG comes back.
    ride_at(&mut ride, 9, 9, 120, Some(75));
    ride_at(&mut ride, 10, 10, 120, Some(65));
    ride_at(&mut ride, 11, 11, 120, Some(75));
    assert_eq!(ride.trainer().resistance(), Some(10));
    ride.trainer_mut().clear_sent();
    ride_at(&mut ride, 12, 16, 120, Some(80));
    assert_eq!(
        ride.trainer().sent,
        [
            target(120, TargetSource::Generated),
            target(140, TargetSource::Generated),
            target(160, TargetSource::Generated),
            target(180, TargetSource::Generated),
            target(200, TargetSource::Workout),
        ]
    );
    let view = ride.view(at(16));
    assert!(!view.spiral);
    assert!(view.messages.iter().all(|m| !m.text.contains("rpm")));
}

#[test]
fn spiral_protection_waits_for_a_cadence_then_counts_none_as_stopped() {
    let mut ride = started_at_200(spiral_settings());
    ride_at(&mut ride, 1, 20, 0, None);
    assert_eq!(
        ride.trainer().resistance(),
        None,
        "no cadence yet: nothing to go by"
    );

    ride_at(&mut ride, 21, 21, 150, Some(90));
    // The 90 rpm reading goes stale after 3 s; then 3 seconds without one.
    ride_at(&mut ride, 22, 26, 0, None);
    assert_eq!(ride.trainer().resistance(), None);
    ride_at(&mut ride, 27, 27, 0, None);
    assert_eq!(ride.trainer().resistance(), Some(10));
}

#[test]
fn spiral_protection_does_nothing_when_off_or_outside_erg() {
    let mut off = started_at_200(settings());
    ride_at(&mut off, 1, 20, 50, Some(0));
    assert_eq!(off.trainer().resistance(), None);

    let mut gears = started_at_200(spiral_settings());
    gears.switch_mode().unwrap();
    ride_at(&mut gears, 1, 20, 50, Some(0));
    assert!(gears.trainer().sent_resistances().is_empty());
    assert!(!gears.view(at(20)).spiral);
}

#[test]
fn spiral_protection_holds_through_a_pause_and_ends_on_a_reconnect() {
    let mut ride = started_at_200(spiral_settings());
    ride_at(&mut ride, 1, 3, 50, Some(30));
    assert_eq!(ride.trainer().resistance(), Some(10));

    ride.pause().unwrap();
    assert_eq!(
        ride.trainer().target(),
        Some(LOW),
        "a pause holds the low target"
    );
    ride.resume(at(4)).unwrap();
    assert_eq!(ride.trainer().resistance(), Some(10), "still spun down");

    ride.trainer_mut().drop_link();
    ride_at(&mut ride, 5, 6, 50, Some(30));
    ride.trainer_mut().restore_link();
    ride_at(&mut ride, 7, 7, 50, Some(30));
    let view = ride.view(at(7));
    assert!(!view.spiral);
    assert!(view.ramping, "the reconnect ramp from the low target");
    assert_eq!(ride.trainer().target(), Some(LOW));
}

#[test]
fn intensity_scales_the_workouts_targets_within_50_to_150_percent() {
    let mut ride = started_erg();
    ride.change_intensity(5).unwrap();
    assert_eq!(
        ride.trainer().sent.last(),
        Some(&target(105, TargetSource::Generated))
    );
    ride.change_intensity(-10).unwrap();
    assert_eq!(
        ride.trainer().sent.last(),
        Some(&target(95, TargetSource::Workout))
    );
    ride.change_intensity(-100).unwrap();
    assert_eq!(ride.view(at(0)).intensity_percent, 50);
    assert_eq!(ride.trainer().target(), Some(50));
    ride.change_intensity(500).unwrap();
    assert_eq!(ride.view(at(0)).intensity_percent, 150);
    assert_eq!(ride.trainer().target(), Some(150));

    // The next step is scaled too.
    ride_for(&mut ride, 1, 12);
    assert_eq!(
        ride.trainer().target(),
        Some(STEADY_MAX),
        "300 W, the steady max"
    );
}

#[test]
fn intensity_above_100_stops_at_the_steady_max_but_never_below_the_workout() {
    for (watts, sent) in [
        (280, target(STEADY_MAX, TargetSource::Generated)),
        (320, target(320, TargetSource::Workout)),
    ] {
        let workout = Workout::from_steps("Hard", vec![step(60, watts)]);
        let mut ride = RideController::new(FakeTrainer::new(), settings(), Some(workout)).unwrap();
        ride.start(at(0), wall(0)).unwrap();
        ride.change_intensity(10).unwrap();
        assert_eq!(ride.trainer().sent.last(), Some(&sent), "{watts} W at 110%");
    }
}

#[test]
fn switching_to_gears_and_back_ramps_up_from_the_riders_power() {
    let mut ride = started_at_200(settings());
    assert_eq!(ride.shift(true), Err(RideError::WrongPhase("shift in ERG")));
    assert_eq!(
        ride.change_grade(true),
        Err(RideError::WrongPhase("change the grade in ERG"))
    );
    assert_eq!(ride.view(at(0)).gears, None);
    ride_at(&mut ride, 1, 3, 150, Some(90));
    ride.trainer_mut().clear_sent();

    // Into gears from the 150 W the rider makes, down to gear 1's 82 W.
    ride.switch_mode().unwrap();
    let view = ride.view(at(3));
    assert!(view.gears_mode);
    assert!(view.gears.is_some());
    ride_at(&mut ride, 4, 8, 150, Some(90));
    assert_eq!(ride.trainer().sent_targets(), [150, 130, 110, 90, 82]);
    ride.shift(true).unwrap();

    ride.trainer_mut().clear_sent();
    ride.switch_mode().unwrap();
    ride_at(&mut ride, 9, 13, 150, Some(90));
    assert_eq!(
        ride.trainer().sent,
        [
            target(150, TargetSource::Generated),
            target(162, TargetSource::Generated),
            target(175, TargetSource::Generated),
            target(187, TargetSource::Generated),
            target(200, TargetSource::Workout),
        ]
    );
    let view = ride.view(at(13));
    assert!(!view.gears_mode);
    assert_eq!(view.gears, None);
    assert_eq!(ride.shift(true), Err(RideError::WrongPhase("shift in ERG")));
}

#[test]
fn a_failed_resistance_level_is_shown_and_sent_again() {
    let mut ride = started_at_200(spiral_settings());
    ride_at(&mut ride, 1, 2, 50, Some(30));
    ride.trainer_mut().fail_next("the trainer did not answer");
    ride_at(&mut ride, 3, 3, 50, Some(30));
    assert_eq!(ride.trainer().sent_resistances(), [10]);
    ride_at(&mut ride, 4, 4, 50, Some(30));
    assert!(last_error(&ride).contains("the resistance level"));
    assert_eq!(ride.trainer().sent_resistances(), [10, 10]);
    assert_eq!(ride.trainer().resistance(), Some(10));
}

#[test]
fn a_free_ride_has_no_intensity_shifting_or_modes() {
    let mut ride = RideController::new(FakeTrainer::new(), settings(), None).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    assert!(ride.change_intensity(5).is_err());
    assert!(ride.shift(true).is_err());
    assert!(ride.change_grade(true).is_err());
    assert!(ride.switch_mode().is_err());
    assert!(ride.trainer().sent.is_empty());
}

#[test]
fn beeps_count_down_the_last_3_seconds_and_mark_the_change() {
    let mut beeping = settings();
    beeping.interval_beeps = true;
    let mut ride =
        RideController::new(FakeTrainer::new(), beeping.clone(), Some(workout())).unwrap();
    ride.start(at(0), wall(0)).unwrap();

    let mut heard = Vec::new();
    for s in 1..=10 {
        ride_for(&mut ride, s, s);
        heard.push((s, ride.take_sounds()));
    }
    use RideSound::{Change, Countdown};
    let expected: Vec<(u64, Vec<RideSound>)> = (1..=10)
        .map(|s| match s {
            7..=9 => (s, vec![Countdown]),
            10 => (s, vec![Change]),
            _ => (s, vec![]),
        })
        .collect();
    assert_eq!(heard, expected);

    // A skip makes no sound; the workout's end does.
    ride_for(&mut ride, 11, 29);
    assert_eq!(ride.take_sounds(), [Countdown, Countdown, Countdown]);
    ride.pause().unwrap();
    ride.skip_step().unwrap();
    assert!(ride.take_sounds().is_empty());

    let mut ride = RideController::new(FakeTrainer::new(), beeping, Some(workout())).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    ride_for(&mut ride, 1, 30);
    assert_eq!(
        ride.take_sounds().last(),
        Some(&Change),
        "the workout is complete"
    );
}

#[test]
fn beeps_off_and_lap_steps_make_no_sound() {
    let mut ride = started_erg();
    ride_for(&mut ride, 1, 30);
    assert!(ride.take_sounds().is_empty(), "beeps are off");

    let mut beeping = settings();
    beeping.interval_beeps = true;
    let lap = Workout::from_steps(
        "Lap",
        vec![Step::lap(Target::Steady(Power::Watts(100))), step(10, 150)],
    );
    let mut ride = RideController::new(FakeTrainer::new(), beeping, Some(lap)).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    ride_for(&mut ride, 1, 30);
    assert!(ride.take_sounds().is_empty());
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

#[test]
fn the_next_step_is_previewed_at_the_current_intensity() {
    let workout = Workout::from_steps(
        "Next",
        vec![
            step(10, 100),
            Step::seconds(20, Target::Ramp(PowerRange::Watts(150, 250))),
            Step::lap(Target::FreeRide),
        ],
    );
    let mut ride = RideController::new(FakeTrainer::new(), settings(), Some(workout)).unwrap();
    ride.start(at(0), wall(0)).unwrap();
    let next = |ride: &RideController<FakeTrainer>| ride.view(at(0)).workout.unwrap().next;
    assert_eq!(
        next(&ride),
        Some(NextStep {
            seconds: Some(20),
            watts: Some((150, 250)),
        })
    );
    ride.change_intensity(-10).unwrap();
    assert_eq!(next(&ride).unwrap().watts, Some((135, 225)));

    ride.skip_step().unwrap();
    assert_eq!(
        next(&ride),
        Some(NextStep {
            seconds: None,
            watts: None,
        })
    );
    ride.skip_step().unwrap();
    assert_eq!(next(&ride), None);
}

/// A heart-rate ride of an hour.
fn heart_rate_ride(target_bpm: u8) -> RideController<FakeTrainer> {
    let hour = Workout::from_steps("Heart rate", vec![step(3600, 110)]);
    let mut ride = RideController::new(FakeTrainer::new(), settings(), Some(hour))
        .unwrap()
        .with_heart_rate(target_bpm);
    ride.start(at(0), wall(0)).unwrap();
    ride
}

/// Ride from `from` to `to` (inclusive) at this heart rate (None: none comes).
fn ride_with_heart_rate(
    ride: &mut RideController<FakeTrainer>,
    from: u64,
    to: u64,
    bpm: Option<u8>,
) {
    for s in from..=to {
        ride.on_measurement(
            at(s),
            Measurement {
                power_watts: ride.trainer().target(),
                cadence_rpm: Some(90),
                heart_rate_bpm: bpm,
                speed_kmh: Some(30.0),
            },
        );
        ride.tick(at(s));
    }
}

#[test]
fn a_heart_rate_ride_moves_the_watts_slowly_to_hold_the_target() {
    let mut ride = heart_rate_ride(130);
    assert_eq!(
        ride.trainer().sent.last(),
        Some(&target(110, TargetSource::Generated)),
        "the start watts, the app's own target"
    );
    // A low heart rate: up a step after every 10 seconds, not before.
    ride_with_heart_rate(&mut ride, 1, 9, Some(120));
    assert_eq!(ride.trainer().target(), Some(110));
    ride_with_heart_rate(&mut ride, 10, 30, Some(120));
    assert_eq!(ride.trainer().sent_targets(), [110, 115, 120, 125]);
    let view = ride.view(at(30));
    assert_eq!(
        view.heart_rate,
        Some(HeartRateView {
            target_bpm: 130,
            watts: 125,
            lost: false
        })
    );

    // Within 2 bpm of the target nothing changes; well above it, down.
    ride_with_heart_rate(&mut ride, 31, 50, Some(131));
    assert_eq!(ride.trainer().target(), Some(125));
    ride_with_heart_rate(&mut ride, 51, 60, Some(150));
    assert!(ride.trainer().target().unwrap() < 125);
}

#[test]
fn in_a_heart_rate_ride_the_intensity_keys_move_the_target_heart_rate() {
    let mut ride = heart_rate_ride(130);
    ride.change_intensity(5).unwrap();
    ride.change_intensity(-1).unwrap();
    let view = ride.view(at(0));
    assert_eq!(view.heart_rate.unwrap().target_bpm, 134);
    assert_eq!(view.intensity_percent, 100, "the watts aren't scaled");
    assert_eq!(ride.trainer().target(), Some(110));
}

#[test]
fn without_a_heart_rate_the_watts_drop_to_the_start_and_the_rider_is_told() {
    let mut ride = heart_rate_ride(150);
    ride_with_heart_rate(&mut ride, 1, 40, Some(120));
    assert!(ride.trainer().target().unwrap() > 110);

    // The last reading counts for 3 s; then 5 s without one.
    ride_with_heart_rate(&mut ride, 41, 47, None);
    assert!(ride.trainer().target().unwrap() > 110);
    ride_with_heart_rate(&mut ride, 48, 48, None);
    assert_eq!(ride.trainer().target(), Some(110));
    assert!(ride.view(at(48)).heart_rate.unwrap().lost);
    assert!(
        last_error(&ride).contains("No heart rate for 5 s: holding 110 W"),
        "{}",
        last_error(&ride)
    );

    // Back: the message goes and the count starts afresh.
    ride_with_heart_rate(&mut ride, 49, 49, Some(120));
    assert!(!ride.view(at(49)).heart_rate.unwrap().lost);
    assert!(!last_error(&ride).contains("No heart rate"));
    // The second it comes back isn't counted: the strap may still be settling.
    ride_with_heart_rate(&mut ride, 50, 58, Some(120));
    assert_eq!(ride.trainer().target(), Some(110));
    ride_with_heart_rate(&mut ride, 59, 59, Some(120));
    assert_eq!(ride.trainer().target(), Some(115));
}

#[test]
fn a_heart_rate_ride_pauses_and_hands_over_to_gears_and_back() {
    let mut ride = heart_rate_ride(150);
    ride_with_heart_rate(&mut ride, 1, 5, Some(120));
    ride.pause().unwrap();
    assert_eq!(ride.trainer().target(), Some(LOW));
    ride.resume(at(6)).unwrap();
    // The count starts afresh after the pause.
    ride_with_heart_rate(&mut ride, 7, 15, Some(120));
    assert_eq!(ride.trainer().target(), Some(110));
    ride_with_heart_rate(&mut ride, 16, 16, Some(120));
    assert_eq!(ride.trainer().target(), Some(115));

    // In gears the heart rate doesn't move anything; back in ERG it ramps to the watts
    // it held.
    ride.switch_mode().unwrap();
    ride_with_heart_rate(&mut ride, 17, 40, Some(120));
    assert_eq!(ride.view(at(40)).heart_rate.unwrap().watts, 115);
    ride.switch_mode().unwrap();
    ride_with_heart_rate(&mut ride, 41, 45, Some(120));
    assert_eq!(ride.trainer().target(), Some(115));
    assert!(!ride.view(at(45)).ramping);
}

#[test]
fn heart_rate_watts_stop_at_the_rides_limits() {
    let mut ride = heart_rate_ride(200);
    ride_with_heart_rate(&mut ride, 1, 400, Some(100));
    assert_eq!(ride.trainer().target(), Some(200), "the most it may hold");
    let mut ride = heart_rate_ride(60);
    ride_with_heart_rate(&mut ride, 1, 400, Some(180));
    assert_eq!(ride.trainer().target(), Some(80), "the least it may hold");
}

fn pedaling_settings() -> RideSettings {
    let mut settings = settings();
    settings.pedaling = PedalRules {
        wait_to_start: true,
        auto_pause: true,
        start_rpm: 70,
        start_seconds: 2,
        stop_seconds: 5,
    };
    settings
}

#[test]
fn a_ride_waits_at_a_light_load_until_the_rider_pedals_then_ramps_up() {
    let mut ride = started_at_200(pedaling_settings());
    assert_eq!(ride.phase(), RidePhase::Waiting);
    assert_eq!(
        ride.trainer().sent,
        [
            TrainerCommand::RequestControl,
            TrainerCommand::Start,
            TrainerCommand::SetResistance { percent: 10 },
        ]
    );
    let view = ride.view(at(0));
    assert_eq!(view.pedal_to_go_rpm, Some(70));

    // Nothing, then slow spinning: still waiting, and the clock hasn't run.
    ride_at(&mut ride, 1, 10, 0, None);
    ride_at(&mut ride, 11, 14, 60, Some(60));
    ride_at(&mut ride, 15, 15, 90, Some(75));
    assert_eq!(ride.phase(), RidePhase::Waiting);
    assert_eq!(ride.view(at(15)).elapsed_seconds, 0);

    // A second second at 70 rpm or more: the clock starts, and ERG ramps from the
    // rider's 120 W to 200 W over 4 s.
    ride.trainer_mut().clear_sent();
    ride_at(&mut ride, 16, 16, 120, Some(80));
    assert_eq!(ride.phase(), RidePhase::Riding);
    ride_at(&mut ride, 17, 21, 120, Some(80));
    assert_eq!(
        ride.trainer().sent,
        [
            target(120, TargetSource::Generated),
            target(140, TargetSource::Generated),
            target(160, TargetSource::Generated),
            target(180, TargetSource::Generated),
            target(200, TargetSource::Workout),
        ]
    );

    // The recording starts when the clock does: no time before it, no clock stop.
    let finished = ride.end(wall(21)).unwrap();
    assert_eq!(finished.ride.started_at, wall(16));
    assert_eq!(finished.samples.len(), 5);
    assert!(finished.clock_stops.is_empty());
}

#[test]
fn start_now_starts_a_waiting_ride_by_hand_and_ending_while_waiting_releases_it() {
    let mut ride = started_at_200(pedaling_settings());
    ride.resume(at(3)).unwrap();
    assert_eq!(ride.phase(), RidePhase::Riding);

    let mut waiting = started_at_200(pedaling_settings());
    waiting.trainer_mut().clear_sent();
    assert!(waiting.end(wall(5)).is_none(), "nothing was recorded");
    assert_eq!(
        waiting.trainer().sent,
        [target(LOW, TargetSource::Generated), TrainerCommand::Reset]
    );
}

#[test]
fn stopping_pedaling_pauses_the_clock_and_pedaling_carries_on() {
    let mut ride = started_at_200(pedaling_settings());
    ride_at(&mut ride, 1, 2, 200, Some(90));
    assert_eq!(ride.phase(), RidePhase::Riding);
    ride_at(&mut ride, 3, 10, 200, Some(90));

    // Coasting a moment (cadence 0 for 4 s) doesn't pause.
    ride_at(&mut ride, 11, 14, 0, Some(0));
    ride_at(&mut ride, 15, 15, 150, Some(85));
    assert_eq!(ride.phase(), RidePhase::Riding);

    // A real stop: no fresh cadence counts as 0; 5 s pauses, with the low target.
    ride_at(&mut ride, 16, 20, 0, Some(0));
    assert_eq!(ride.phase(), RidePhase::Paused);
    assert_eq!(
        ride.trainer().sent.last(),
        Some(&target(LOW, TargetSource::Generated))
    );
    let view = ride.view(at(20));
    assert_eq!(view.pedal_to_go_rpm, Some(70));
    assert!(view
        .messages
        .iter()
        .any(|m| m.text.starts_with("Paused: you stopped pedaling")));
    let paused_at = view.elapsed_seconds;
    ride_at(&mut ride, 21, 40, 0, Some(0));
    assert_eq!(ride.view(at(40)).elapsed_seconds, paused_at);

    // Pedaling again for 2 s carries on.
    ride_at(&mut ride, 41, 42, 150, Some(80));
    assert_eq!(ride.phase(), RidePhase::Riding);
    let view = ride.view(at(42));
    assert!(view.messages.iter().all(|m| !m.text.starts_with("Paused")));
    ride_at(&mut ride, 43, 50, 200, Some(90));
    assert_eq!(
        ride.trainer().sent.last(),
        Some(&target(200, TargetSource::Workout))
    );
    let finished = ride.end(wall(50)).unwrap();
    assert_eq!(finished.clock_stops.len(), 1, "{:?}", finished.clock_stops);
}

#[test]
fn a_pause_by_hand_waits_until_the_rider_slows_down_before_pedaling_carries_on() {
    let mut ride = started_at_200(pedaling_settings());
    ride_at(&mut ride, 1, 5, 200, Some(90));
    ride.pause().unwrap();
    // Still pedaling hard: the pause holds.
    ride_at(&mut ride, 6, 12, 150, Some(90));
    assert_eq!(ride.phase(), RidePhase::Paused);
    // Slower, then up again: it carries on.
    ride_at(&mut ride, 13, 13, 100, Some(50));
    ride_at(&mut ride, 14, 15, 150, Some(80));
    assert_eq!(ride.phase(), RidePhase::Riding);
}

#[test]
fn pedaling_never_takes_control_back_from_another_app() {
    let mut ride = started_at_200(pedaling_settings());
    ride_at(&mut ride, 1, 5, 200, Some(90));
    ride.trainer_mut().take_control_away();
    ride_at(&mut ride, 6, 6, 200, Some(90));
    assert_eq!(ride.phase(), RidePhase::Paused);
    ride.trainer_mut().clear_sent();
    ride_at(&mut ride, 7, 7, 50, Some(40));
    ride_at(&mut ride, 8, 20, 150, Some(90));
    assert_eq!(ride.phase(), RidePhase::Paused);
    assert!(ride.trainer().sent.is_empty());
    assert_eq!(ride.view(at(20)).pedal_to_go_rpm, None);
}

#[test]
fn with_pedaling_off_the_clock_runs_from_the_start_and_never_pauses_itself() {
    let mut ride = started_at_200(settings());
    assert_eq!(ride.phase(), RidePhase::Riding);
    ride_at(&mut ride, 1, 30, 0, Some(0));
    assert_eq!(ride.phase(), RidePhase::Riding);
    assert_eq!(ride.view(at(30)).elapsed_seconds, 30);
}
