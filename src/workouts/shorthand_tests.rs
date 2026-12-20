//! Tests for the shorthand reader and writer.

use super::*;

fn pct(p: f64) -> Target {
    Target::Steady(Power::PercentFtp(p))
}

fn read(text: &str) -> Workout {
    read_shorthand(text, "W").unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// The error for `text`, as the rider sees it.
fn error(text: &str) -> String {
    read_shorthand(text, "W").unwrap_err().to_string()
}

/// The error for one step line, on line 1.
fn step_error(step: &str) -> String {
    error(&format!("- {step}\n"))
}

fn one_step(step: &str) -> Step {
    let workout = read(&format!("- {step}\n"));
    let step = workout.steps().next().unwrap().clone();
    step
}

const BRIEF_EXAMPLE: &str = "# SST 3x15
# From Garmin Connect, scheduled 2026-12-14.
Warmup
- 10m ramp 50-75%

Main Set 3x
# cue: Stay seated, smooth pedaling
- 15m 88-93% 90rpm
- 5m 55%

Cooldown
- 8m ramp 65-45%
";

#[test]
fn reads_the_example_in_the_brief() {
    let workout = read_shorthand(BRIEF_EXAMPLE, "SST 3x15").unwrap();
    assert_eq!(workout.name, "SST 3x15");
    assert_eq!(
        workout.description,
        ["SST 3x15", "From Garmin Connect, scheduled 2026-12-14."]
    );
    let mut main_first = Step::seconds(900, Target::Band(PowerRange::PercentFtp(88.0, 93.0)));
    main_first.cadence = Some(Cadence {
        low_rpm: 90,
        high_rpm: 90,
    });
    main_first.cues = vec!["Stay seated, smooth pedaling".to_string()];
    assert_eq!(
        workout.blocks,
        [
            Block::once(
                Some("Warmup"),
                vec![Step::seconds(
                    600,
                    Target::Ramp(PowerRange::PercentFtp(50.0, 75.0))
                )]
            ),
            Block {
                name: Some("Main Set".to_string()),
                repeat: 3,
                steps: vec![main_first, Step::seconds(300, pct(55.0))],
            },
            Block::once(
                Some("Cooldown"),
                vec![Step::seconds(
                    480,
                    Target::Ramp(PowerRange::PercentFtp(65.0, 45.0))
                )]
            ),
        ]
    );
    assert_eq!(workout.seconds(), 600 + 3 * 1200 + 480);
}

#[test]
fn the_brief_example_is_written_back_as_it_was() {
    let workout = read_shorthand(BRIEF_EXAMPLE, "SST 3x15").unwrap();
    // The writer puts a blank line after the description.
    assert_eq!(
        write_shorthand(&workout),
        BRIEF_EXAMPLE.replacen("\nWarmup", "\n\nWarmup", 1)
    );
}

#[test]
fn every_duration_form_reads() {
    for (text, seconds) in [
        ("1h5m", 3900),
        ("1h", 3600),
        ("12m", 720),
        ("1m30", 90),
        ("1m30s", 90),
        ("30s", 30),
        ("1h30s", 3630),
        ("1H5M", 3900),
    ] {
        assert_eq!(
            one_step(&format!("{text} 50%")).length,
            Length::Seconds(seconds),
            "{text}"
        );
    }
    assert_eq!(one_step("lap 50%").length, Length::Lap);
}

#[test]
fn every_target_form_reads() {
    for (text, target) in [
        ("92%", pct(92.0)),
        ("62.5%", pct(62.5)),
        ("88-93%", Target::Band(PowerRange::PercentFtp(88.0, 93.0))),
        (
            "ramp 50-75%",
            Target::Ramp(PowerRange::PercentFtp(50.0, 75.0)),
        ),
        (
            "ramp 75-50%",
            Target::Ramp(PowerRange::PercentFtp(75.0, 50.0)),
        ),
        ("250w", Target::Steady(Power::Watts(250))),
        ("250W", Target::Steady(Power::Watts(250))),
        ("240-260w", Target::Band(PowerRange::Watts(240, 260))),
        ("ramp 100-200w", Target::Ramp(PowerRange::Watts(100, 200))),
        ("freeride", Target::FreeRide),
    ] {
        assert_eq!(one_step(&format!("5m {text}")).target, target, "{text}");
    }
}

#[test]
fn cadence_is_one_value_or_a_range() {
    assert_eq!(
        one_step("5m 90% 85-95rpm").cadence,
        Some(Cadence {
            low_rpm: 85,
            high_rpm: 95
        })
    );
    assert_eq!(
        one_step("5m 90% 100RPM").cadence,
        Some(Cadence {
            low_rpm: 100,
            high_rpm: 100
        })
    );
    assert_eq!(one_step("5m 90%").cadence, None);
}

#[test]
fn steps_without_a_header_and_bare_repeats_are_blocks_too() {
    let workout = read("- 5m 50%\n\n3x\n- 30s 120%\n- 30s 50%\n\n- 5m 40%\n");
    let shape: Vec<(Option<&str>, u32, usize)> = workout
        .blocks
        .iter()
        .map(|b| (b.name.as_deref(), b.repeat, b.steps.len()))
        .collect();
    assert_eq!(shape, [(None, 1, 1), (None, 3, 2), (None, 1, 1)]);
    assert_eq!(workout.step_count(), 8);
}

#[test]
fn a_header_ends_the_block_before_it_even_without_a_blank_line() {
    let workout = read("Warmup\n- 5m 50%\nMain Set 2x\n- 1m 100%\n");
    assert_eq!(workout.blocks.len(), 2);
    assert_eq!(workout.blocks[1].repeat, 2);
}

#[test]
fn comments_after_the_start_are_ignored_and_cues_go_with_the_next_step() {
    let workout = read(
        "# Description\n\n# More description\nWarmup\n# just a note\n# cue: one\n# CUE: two\n\
         - 5m 50%\n- 5m 60%\n",
    );
    assert_eq!(workout.description, ["Description", "More description"]);
    let steps: Vec<&Step> = workout.steps().collect();
    assert_eq!(steps[0].cues, ["one", "two"]);
    assert!(steps[1].cues.is_empty());
}

#[test]
fn crlf_and_a_byte_order_mark_are_fine() {
    let workout = read("\u{feff}# Desc\r\nWarmup\r\n- 5m 50%\r\n");
    assert_eq!(workout.description, ["Desc"]);
    assert_eq!(workout.step_count(), 1);
}

#[test]
fn what_v1_doesnt_support_is_a_clear_error() {
    assert!(step_error("10m Z3").contains("zone targets aren't supported"));
    assert!(step_error("10m Z2 HR").contains("zone targets aren't supported"));
    assert!(step_error("10m 130-140bpm HR").contains("heart-rate targets aren't supported"));
    assert!(step_error("2.00km 75%").contains("distance steps aren't supported"));
    assert!(step_error("10m 75% HR").contains("heart-rate targets aren't supported"));
}

#[test]
fn cue_text_on_a_step_line_is_an_error_that_says_where_it_goes() {
    for step in ["Hard 5m 90%", "5m 90% stay seated", "5m Steady 90%"] {
        let message = step_error(step);
        assert!(message.starts_with("line 1: "), "{message}");
        assert!(message.contains("# cue:"), "{step}: {message}");
    }
}

#[test]
fn errors_name_their_line() {
    let cases = [
        (
            "Warmup\n- 5m 50%\n\nMain Set\n\n- 5m 90%\n",
            "line 4: Main Set has no steps",
        ),
        (
            "Warmup\nMain Set\n- 5m 90%\n",
            "line 1: Warmup has no steps",
        ),
        (
            "Warmup\n- 5m 50%\n# cue: Go\n",
            "line 3: a cue goes before a step",
        ),
        (
            "Main Set 0x\n- 5m 50%\n",
            "line 1: 0x: a block repeats 1 to 100 times",
        ),
        (
            "Main Set 101x\n- 5m 50%\n",
            "line 1: 101x: a block repeats 1 to 100 times",
        ),
        ("# cue:\n- 5m 50%\n", "line 1: the cue has no text"),
        ("- 5m\n", "line 1: the step has no target"),
        ("-\n", "line 1: the step is empty"),
        (
            "- 5m 90% 90rpm 100rpm\n",
            "line 1: \"100rpm\" isn't a cadence",
        ),
        (
            "- 5m 90% # easy\n",
            "line 1: a comment goes on its own line",
        ),
        ("- 5m 93-88%\n", "line 1: its band goes from high to low"),
        (
            "- lap ramp 50-70%\n",
            "line 1: a ramp needs a fixed length, not lap",
        ),
        (
            "- 5m ramp 50%\n",
            "line 1: \"ramp 50%\": a ramp needs two ends",
        ),
        ("- 5m ramp\n", "line 1: a ramp needs its two ends"),
        ("- 5m 250.5w\n", "line 1: \"250.5w\" isn't a target"),
        ("- 5m 1e2%\n", "line 1: \"1e2%\" isn't a target"),
        ("- 5m -5%\n", "line 1: \"-5%\" isn't a target"),
        ("- 5m 90% 0rpm\n", "line 1: 0-0 rpm isn't a cadence range"),
        ("- 5m 90% 300rpm\n", "line 1: \"300rpm\" isn't a cadence"),
        ("- 1h30 50%\n", "line 1: \"1h30\" isn't a duration"),
        ("- 30 50%\n", "line 1: \"30\" isn't a duration"),
        ("- 0s 50%\n", "line 1: \"0s\" lasts no time"),
        ("- 5s5m 50%\n", "line 1: \"5s5m\" isn't a duration"),
        (
            "- 3x 2m 120%\n",
            "line 1: \"3x\" isn't a duration; a block that repeats has a line of its own above \
             its steps, like \"Main Set 3x\"",
        ),
        (
            "- fast 120%\n",
            "line 1: \"fast\" isn't a duration like 10m, 1m30s, 1h5m or lap; cue text goes on a \
             \"# cue:\" line before the step",
        ),
        (
            "- 5m 50-\n",
            "line 1: \"50-\" isn't a target like 75%, 88-93%, ramp 50-75%, 250w or freeride",
        ),
        (
            "- 5m 90% seated\n",
            "line 1: \"seated\" isn't a cadence and nothing else goes after the target; cue text \
             goes on a \"# cue:\" line before the step",
        ),
        (
            "- 99999999999h 50%\n",
            "line 1: \"99999999999h\" is too long",
        ),
        ("Warmup\n10m 50%\n", "line 2: \"10m 50%\" reads as a step"),
        ("# Only a description\n", "the workout has no steps"),
        ("", "the workout has no steps"),
    ];
    for (text, expected) in cases {
        let message = error(text);
        assert!(message.starts_with(expected), "{text:?}: {message}");
    }
    // Only a word that reads like prose gets the hint about cues.
    for text in ["- 5m 50-\n", "- 30 50%\n", "- 5m 90% 100rpm2\n"] {
        let message = error(text);
        assert!(!message.contains("cue"), "{text:?}: {message}");
    }
}

#[test]
fn written_workouts_read_back_the_same() {
    let mut cued = Step::seconds(95, Target::Band(PowerRange::Watts(240, 260)));
    cued.cues = vec!["First".to_string(), "Second: with a colon".to_string()];
    cued.cadence = Some(Cadence {
        low_rpm: 85,
        high_rpm: 95,
    });
    let workouts = [
        Workout::from_steps("Plain", vec![Step::seconds(600, pct(62.5))]),
        Workout {
            name: "Everything".to_string(),
            description: vec![
                "First line".to_string(),
                String::new(),
                "  indented".to_string(),
            ],
            blocks: vec![
                Block::once(
                    Some("Warmup"),
                    vec![Step::seconds(
                        3630,
                        Target::Ramp(PowerRange::PercentFtp(40.5, 75.25)),
                    )],
                ),
                Block {
                    name: None,
                    repeat: 4,
                    steps: vec![cued, Step::lap(Target::FreeRide)],
                },
                Block::once(Some("Set 2x"), vec![Step::lap(pct(50.0))]),
                Block {
                    name: Some("Over-unders".to_string()),
                    repeat: 2,
                    steps: vec![Step::seconds(1, Target::Steady(Power::Watts(1000)))],
                },
                Block::once(None, vec![Step::seconds(3600, pct(0.0))]),
            ],
        },
    ];
    for workout in workouts {
        let text = write_shorthand(&workout);
        let back = read_shorthand(&text, &workout.name).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!(back, workout, "{text}");
        assert_eq!(write_shorthand(&back), text);
    }
}

#[test]
fn steps_are_written_in_the_short_forms() {
    assert_eq!(duration_text(3900), "1h5m");
    assert_eq!(duration_text(90), "1m30s");
    assert_eq!(duration_text(3630), "1h30s");
    assert_eq!(duration_text(30), "30s");
    assert_eq!(duration_text(720), "12m");
    let mut step = Step::seconds(900, Target::Band(PowerRange::PercentFtp(88.0, 93.0)));
    step.cadence = Some(Cadence {
        low_rpm: 90,
        high_rpm: 90,
    });
    assert_eq!(step_text(&step), "15m 88-93% 90rpm");
    assert_eq!(step_text(&Step::lap(Target::FreeRide)), "lap freeride");
    assert_eq!(
        step_text(&Step::seconds(
            60,
            Target::Ramp(PowerRange::PercentFtp(62.5, 80.0))
        )),
        "1m ramp 62.5-80%"
    );
}

#[test]
fn reads_what_garmin_pull_writes() {
    let text = "# Sweet Spot 3x12
# From Garmin Connect, scheduled 2026-12-14. Sport: cycling. Length: 1h6m.
# Description: Classic sweet spot.
# Check before riding:
#   - Steps with no power target are written as 'freeride'.

Warmup
- 10m freeride
- 1m30s 60-70%

Main Set 3x
# cue: Hold 90 rpm
- 12m 88-94% 85-95rpm
- 4m 55%
- 30s freeride 90-100rpm

Cooldown
- lap 50%
";
    let workout = read_shorthand(text, "Sweet Spot 3x12").unwrap();
    assert_eq!(workout.description.len(), 5);
    assert_eq!(
        workout.description[4],
        "  - Steps with no power target are written as 'freeride'."
    );
    assert_eq!(workout.step_count(), 2 + 9 + 1);
    assert!(workout.has_laps());
    let free = workout.steps().nth(4).unwrap();
    assert_eq!(free.target, Target::FreeRide);
    assert_eq!(
        free.cadence,
        Some(Cadence {
            low_rpm: 90,
            high_rpm: 100
        })
    );
}
