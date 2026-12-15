//! Tests for fitting a workout to a length and changing its intensity.

use super::*;
use crate::workouts::shorthand::{read_shorthand, rewrite_steps, step_lines};

const FTP: u16 = 200;
/// The top of zone 2 by default.
const ENDURANCE_TOP: f64 = 75.0;

/// 78 minutes: 33 flexible (warm-up, recoveries, cool-down) and 45 key.
const SST: &str = "# SST 3x15
Warmup
- 10m ramp 50-75%

Main Set 3x
# cue: Stay seated
- 15m 88-93% 90rpm
- 5m 55%

Cooldown
- 8m ramp 65-45%
";

fn read(text: &str) -> Workout {
    read_shorthand(text, "W").unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// Each step's length in seconds, before repeats, or 0 for a lap step.
fn lengths(workout: &Workout) -> Vec<u32> {
    workout
        .blocks
        .iter()
        .flat_map(|b| &b.steps)
        .map(|s| s.fixed_seconds().unwrap_or(0))
        .collect()
}

fn fit(text: &str, minutes: u32) -> Result<Fitted, String> {
    fit_to_seconds(&read(text), minutes * 60, FTP, ENDURANCE_TOP)
}

#[test]
fn a_longer_fit_stretches_only_the_flexible_steps() {
    let fitted = fit(SST, 90).unwrap();
    assert_eq!(fitted.seconds, 90 * 60);
    assert_eq!(fitted.workout.seconds(), 90 * 60);
    assert_eq!(fitted.key_factor, 1.0);
    assert!((fitted.flexible_factor - 45.0 / 33.0).abs() < 1e-9);
    // Recoveries 300 s × 1.36 = 409 → 410; the cool-down 654.5 → 655; the warm-up 818 →
    // 820, less the 5 s rounding left over.
    assert_eq!(lengths(&fitted.workout), vec![815, 900, 410, 655]);
}

#[test]
fn a_short_fit_halves_the_flexible_steps_then_trims_the_key_intervals() {
    let fitted = fit(SST, 60).unwrap();
    assert_eq!(fitted.workout.seconds(), 3600);
    assert_eq!(fitted.flexible_factor, FLEX_MIN);
    assert!((fitted.key_factor - 2610.0 / 2700.0).abs() < 1e-9);
    assert_eq!(lengths(&fitted.workout), vec![300, 870, 150, 240]);
    // Targets, cadence, cues and repeats stay.
    let main = &fitted.workout.blocks[1];
    assert_eq!(main.repeat, 3);
    assert_eq!(main.steps[0].cues, vec!["Stay seated".to_string()]);
    assert_eq!(main.steps[0].target, read(SST).blocks[1].steps[0].target);
    assert!(main.steps[0].cadence.is_some());
}

#[test]
fn a_fit_that_would_wreck_the_key_intervals_says_what_fits() {
    let error = fit(SST, 20).unwrap_err();
    assert_eq!(
        error,
        "20 minutes would change the key intervals to less than half their length; this \
         workout fits into 39 to 156 minutes"
    );
    let error = fit(SST, 200).unwrap_err();
    assert!(error.contains("more than twice their length"), "{error}");
}

#[test]
fn a_workout_of_one_kind_scales_as_a_whole() {
    let endurance = fit("- 60m 65%\n", 150).unwrap();
    assert_eq!(lengths(&endurance.workout), vec![9000]);

    // 20 flexible minutes and 20 key: 50 minutes stretches only the flexible ones.
    let threshold = fit("- 10m 50%\n- 20m 95%\n- 10m 50%\n", 50).unwrap();
    assert_eq!(lengths(&threshold.workout), vec![900, 1200, 900]);

    let key_only = fit("- 10m 95%\n", 15).unwrap();
    assert_eq!(lengths(&key_only.workout), vec![900]);
    assert_eq!(key_only.flexible_factor, 1.0);
}

#[test]
fn lap_steps_stay_and_free_rides_are_flexible() {
    let text = "- 10m 60%\n- lap 60%\n- 5m freeride\n- 10m 100%\n";
    let fitted = fit(text, 35).unwrap();
    // 15 flexible minutes become 25; the key 10 and the lap stay.
    assert_eq!(lengths(&fitted.workout), vec![1000, 0, 500, 600]);
    assert_eq!(fitted.workout.seconds(), 35 * 60);

    assert_eq!(
        fit("- lap 60%\n", 30).unwrap_err(),
        "the workout has no fixed-length steps to fit"
    );
}

#[test]
fn the_same_length_changes_nothing() {
    let fitted = fit(SST, 78).unwrap();
    assert_eq!(fitted.workout, read(SST));
}

#[test]
fn the_top_of_zone_2_is_flexible_and_above_it_is_key() {
    let at_top = read("- 10m 75%\n");
    let above = read("- 10m 75.1%\n");
    let ramp = read("- 10m ramp 50-80%\n");
    let watts = read("- 10m 150w\n");
    let step = |w: &Workout| w.steps().next().unwrap().clone();
    assert!(is_flexible(&step(&at_top), FTP, ENDURANCE_TOP));
    assert!(!is_flexible(&step(&above), FTP, ENDURANCE_TOP));
    assert!(!is_flexible(&step(&ramp), FTP, ENDURANCE_TOP));
    // 150 W is 75% of 200 W.
    assert!(is_flexible(&step(&watts), FTP, ENDURANCE_TOP));
}

#[test]
fn intensity_scales_every_target_but_free_rides() {
    let workout =
        read("- 5m ramp 50-75%\n- 4m 90% 95rpm\n- 3m 240-260w\n- 2m freeride\n- 1m 250w\n");
    let harder = change_intensity(&workout, 5.0).unwrap();
    let targets: Vec<Target> = harder.steps().map(|s| s.target).collect();
    assert_eq!(
        targets,
        vec![
            Target::Ramp(PowerRange::PercentFtp(52.5, 78.8)),
            Target::Steady(Power::PercentFtp(94.5)),
            Target::Band(PowerRange::Watts(252, 273)),
            Target::FreeRide,
            Target::Steady(Power::Watts(263)),
        ]
    );
    assert_eq!(
        harder.steps().nth(1).unwrap().cadence,
        workout.steps().nth(1).unwrap().cadence
    );
    assert_eq!(lengths(&harder), lengths(&workout));

    let easier = change_intensity(&read("- 4m 100%\n"), -10.0).unwrap();
    assert_eq!(
        easier.steps().next().unwrap().target,
        Target::Steady(Power::PercentFtp(90.0))
    );

    assert_eq!(
        change_intensity(&workout, 60.0).unwrap_err(),
        "intensity can change by up to 50% at a time"
    );
}

#[test]
fn step_lines_are_found_in_order() {
    assert_eq!(step_lines(SST), vec![3, 7, 8, 11]);
}

#[test]
fn only_the_changed_step_lines_are_rewritten() {
    let text = "# Keep this comment\r\nWarmup\r\n  - 10m ramp 50-75%\r\n\r\n# a note in the middle\r\n3x\r\n# cue: Go\r\n- 1m30 120%\r\n- 2m 50.00%\r\n- lap freeride";
    let before = read(text);
    let after = change_intensity(&before, 10.0).unwrap();
    let rewritten = rewrite_steps(text, &before, &after);
    assert_eq!(
        rewritten,
        "# Keep this comment\r\nWarmup\r\n  - 10m ramp 55-82.5%\r\n\r\n# a note in the middle\r\n3x\r\n# cue: Go\r\n- 1m30s 132%\r\n- 2m 55%\r\n- lap freeride"
    );
    assert_eq!(read(&rewritten), after);

    // A minute longer: the flexible steps ×1.0625. The key step keeps its own spelling.
    let fitted = fit_to_seconds(&before, 1290, FTP, ENDURANCE_TOP).unwrap();
    let rewritten = rewrite_steps(text, &before, &fitted.workout);
    assert_eq!(
        rewritten,
        "# Keep this comment\r\nWarmup\r\n  - 10m30s ramp 50-75%\r\n\r\n# a note in the middle\r\n3x\r\n# cue: Go\r\n- 1m30 120%\r\n- 2m10s 50%\r\n- lap freeride"
    );
    assert_eq!(read(&rewritten), fitted.workout);
}
