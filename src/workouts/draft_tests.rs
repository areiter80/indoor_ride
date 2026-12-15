//! Tests for reading a builder draft and rescaling it.

use super::*;

const LIMITS: StepLimits = StepLimits {
    ftp_watts: 200,
    steady_max_watts: 300,
    ceiling_watts: 800,
    long_step_seconds: 60,
};

fn zones() -> ZoneBounds {
    ZoneBounds {
        tops: [55.0, 75.0, 90.0, 105.0, 120.0, 150.0],
        sweet_spot: (88.0, 94.0),
    }
}

fn analysed(text: &str) -> Analysis {
    analyse(text, "Draft", LIMITS, &zones())
}

#[test]
fn a_good_draft_reads_with_its_numbers() {
    let analysis = analysed("# Easy\nWarmup\n- 10m ramp 50-75%\n\n- 20m 65%\n");
    let workout = analysis.workout.as_ref().unwrap();
    assert_eq!(workout.name, "Draft");
    assert_eq!(workout.description, vec!["Easy".to_string()]);
    assert!(analysis.is_usable());
    assert_eq!(analysis.problem_line(), None);
    assert_eq!(analysis.stats.as_ref().unwrap().seconds, 1800);
    assert!(analysis.high_steps.is_empty());
    assert!(analysis.reads);
    assert_eq!(analysis.step_lines, vec![3, 5]);
}

#[test]
fn a_line_that_does_not_read_is_a_problem_on_that_line() {
    let analysis = analysed("Warmup\n- 10m ramp 50-75%\n- 5m 60x\n");
    let problem = analysis.workout.as_ref().unwrap_err();
    assert_eq!(problem.line, Some(3));
    assert!(problem.to_string().starts_with("Line 3: "), "{problem}");
    assert!(!analysis.is_usable());
    assert!(!analysis.reads);
    assert_eq!(analysis.stats, None);
}

#[test]
fn a_short_high_step_is_flagged_on_its_line() {
    let analysis = analysed("- 10m 50%\n\n3x\n# cue: Go\n- 20s 160%\n- 40s 50%\n");
    assert!(analysis.is_usable());
    assert_eq!(analysis.high_steps.len(), 1);
    let high = analysis.high_steps[0];
    assert_eq!(high.step.step, 2);
    assert_eq!(high.step.peak_watts, 320);
    assert_eq!(high.line, Some(5));
}

#[test]
fn a_long_high_step_is_a_problem_on_its_line() {
    let analysis = analysed("- 10m 50%\n\n# cue: Hold on\n- 2m 160%\n");
    assert!(analysis.reads, "it reads, so intensity can still fix it");
    let problem = analysis.workout.unwrap_err();
    assert_eq!(problem.line, Some(4));
    assert!(
        problem.message.contains("above the steady max"),
        "{problem}"
    );
}

#[test]
fn an_empty_draft_says_how_to_start() {
    let problem = analysed(" \n\n").workout.unwrap_err();
    assert_eq!(problem.line, None);
    assert!(problem.message.starts_with("No steps yet."));
}

#[test]
fn a_draft_without_a_name_still_reads() {
    let analysis = analyse("- 10m 60%\n", "  ", LIMITS, &zones());
    assert_eq!(analysis.workout.unwrap().name, UNNAMED);
}

#[test]
fn fitting_rewrites_the_changed_steps_and_says_how() {
    let text = "# Keep\n- 10m 60%\n- 10m 100%\n- 10m 60%\n";
    let (fitted, what) = fit_text(text, 40, 200, &zones()).unwrap();
    assert_eq!(fitted, "# Keep\n- 15m 60%\n- 10m 100%\n- 15m 60%\n");
    assert_eq!(
        what,
        "Fitted to 40 minutes: recoveries, warm-up, cool-down and endurance steps ×1.50; \
         key intervals unchanged."
    );

    let (same, what) = fit_text(text, 30, 200, &zones()).unwrap();
    assert_eq!(same, text);
    assert_eq!(what, "It's 30 minutes already.");

    let with_lap = "- 10m 60%\n- lap 60%\n- 10m 100%\n";
    let (fitted, what) = fit_text(with_lap, 25, 200, &zones()).unwrap();
    assert_eq!(fitted, "- 15m 60%\n- lap 60%\n- 10m 100%\n");
    assert!(
        what.ends_with(" The open-ended step isn't counted."),
        "{what}"
    );
    let (_, what) = fit_text(with_lap, 20, 200, &zones()).unwrap();
    assert_eq!(
        what,
        "It's 20 minutes already. The open-ended step isn't counted."
    );

    assert!(fit_text("- 5m 60x\n", 30, 200, &zones())
        .unwrap_err()
        .starts_with("line 1: "));
}

#[test]
fn intensity_rewrites_the_targets_and_says_how() {
    let text = "- 10m 60%\n- 5m freeride\n";
    let (harder, what) = intensity_text(text, 5.0).unwrap();
    assert_eq!(harder, "- 10m 63%\n- 5m freeride\n");
    assert_eq!(what, "Every target 5% harder.");
    let (easier, what) = intensity_text(text, -1.0).unwrap();
    assert_eq!(easier, "- 10m 59.4%\n- 5m freeride\n");
    assert_eq!(what, "Every target 1% easier.");
}
