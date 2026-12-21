//! Tests for the `.mrc` and `.erg` reader and the `.mrc` writer. The reading tests started
//! from Fiets' `erg.rs` tests (see `course.rs`).

use super::*;
use crate::workouts::types::{Block, Cadence};

fn pct(p: f64) -> Target {
    Target::Steady(Power::PercentFtp(p))
}

fn ramp(from: f64, to: f64) -> Target {
    Target::Ramp(PowerRange::PercentFtp(from, to))
}

fn targets(imported: &Imported) -> Vec<(Option<u32>, Target)> {
    imported
        .workout
        .steps()
        .map(|s| (s.fixed_seconds(), s.target))
        .collect()
}

const MRC: &str = "[COURSE HEADER]
VERSION = 2
UNITS = ENGLISH
DESCRIPTION = Two 10-minute sweet spot intervals.
FILE NAME = sweet-spot.mrc
MINUTES PERCENT
[END COURSE HEADER]
[COURSE DATA]
0.00	40
10.00	75
10.00	90
15.00	90
20.00	90
20.00	50
25.00	50
25.00	90
35.00	90
35.00	50
35.33	30
[END COURSE DATA]
";

#[test]
fn reads_an_mrc_file_with_steps_and_ramps() {
    let imported = read_course(MRC, "Sweet spot 2x10", None).unwrap();

    assert_eq!(imported.workout.name, "Sweet spot 2x10");
    assert_eq!(
        imported.workout.description,
        ["Two 10-minute sweet spot intervals."]
    );
    assert_eq!(
        targets(&imported),
        [
            (Some(600), ramp(40.0, 75.0)),
            (Some(600), pct(90.0)),
            (Some(300), pct(50.0)),
            (Some(600), pct(90.0)),
            (Some(20), ramp(50.0, 30.0)),
        ]
    );
    assert!(imported.notes.is_empty());
}

#[test]
fn decimal_percentages_are_kept_to_two_places() {
    let mrc = "MINUTES PERCENT\n[COURSE DATA]\n0 62.5\n1 62.5\n1 88.888888\n2 88.888888\n";
    assert_eq!(
        targets(&read_course(mrc, "m", None).unwrap()),
        [(Some(60), pct(62.5)), (Some(60), pct(88.89))]
    );
}

#[test]
fn watts_become_percent_of_the_files_ftp_before_the_one_chosen() {
    let erg = "[COURSE HEADER]\nFTP = 250\nMINUTES WATTS\n[END COURSE HEADER]\n\
               [COURSE DATA]\n0 125\n1 125\n1 300\n2 300\n[END COURSE DATA]\n";

    let imported = read_course(erg, "Threshold", Some(200)).unwrap();

    assert_eq!(imported.workout.name, "Threshold");
    assert!(imported.workout.description.is_empty());
    assert_eq!(
        targets(&imported),
        [(Some(60), pct(50.0)), (Some(60), pct(120.0))]
    );
}

#[test]
fn watts_without_an_ftp_in_the_file_need_one_chosen() {
    let erg = "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n\
               [COURSE DATA]\n0 100\n1 300\n[END COURSE DATA]\n";

    assert_eq!(read_course(erg, "w", None), Err(ReadError::NeedsFtp));
    assert_eq!(read_course(erg, "w", Some(0)), Err(ReadError::NeedsFtp));
    assert_eq!(
        targets(&read_course(erg, "w", Some(200)).unwrap()),
        [(Some(60), ramp(50.0, 150.0))]
    );
}

#[test]
fn crlf_lines_lower_case_tags_and_a_byte_order_mark_are_read() {
    let mrc = "\u{feff}[course header]\r\nminutes  percent\r\n[end course header]\r\n\
               [course data]\r\n0.00\t60\r\n\r\n2.50\t60\r\n[end course data]\r\n";

    assert_eq!(
        targets(&read_course(mrc, "m", None).unwrap()),
        [(Some(150), pct(60.0))]
    );
}

#[test]
fn course_text_is_left_out_with_a_note() {
    let mrc = "MINUTES PERCENT\n[COURSE DATA]\n0 60\n1 60\n[END COURSE DATA]\n\
               [COURSE TEXT]\n0\tGo!\t10\n30\tKeep going\t10\n[END COURSE TEXT]\n";

    let imported = read_course(mrc, "m", None).unwrap();
    assert_eq!(imported.notes.len(), 1);
    assert!(
        imported.notes[0].contains("Left out 2 coaching texts"),
        "{:?}",
        imported.notes
    );
}

#[test]
fn a_file_without_course_data_units_or_steps_is_an_error() {
    let error = |text: &str| read_course(text, "x", None).unwrap_err().to_string();
    assert!(error("[COURSE HEADER]\nMINUTES PERCENT\n").contains("no [COURSE DATA]"));
    assert!(error("[COURSE HEADER]\n[COURSE DATA]\n0 50\n1 50\n").contains("percent or watts"));
    assert_eq!(
        error("MINUTES GRADE\n[COURSE DATA]\n0 5\n"),
        "line 1: \"MINUTES GRADE\": the powers must be PERCENT, FTP or WATTS"
    );
    assert!(error("MINUTES PERCENT\n[COURSE DATA]\n0 50\n").contains("no steps"));
    assert!(error("MINUTES PERCENT\n[COURSE DATA]\n0 50\n0 60\n").contains("no steps"));
}

#[test]
fn a_header_line_that_cant_be_read_is_an_error_with_its_line() {
    assert_eq!(
        read_course(
            "[COURSE HEADER]\nVERSION = 2\nsomething odd\nMINUTES PERCENT\n[COURSE DATA]\n",
            "x",
            None
        ),
        Err(ReadError::line(
            3,
            "\"something odd\" isn't a KEY = value header line"
        ))
    );
    assert_eq!(
        read_course("FTP = lots\nMINUTES WATTS\n[COURSE DATA]\n", "x", None),
        Err(ReadError::line(1, "\"lots\" isn't an FTP in watts"))
    );
}

#[test]
fn perfpro_comment_lines_are_skipped() {
    let mrc = "[COURSE HEADER]
; Edited with PerfPRO Studio (v5.75.43). To avoid errors use the PerfPRO Studio ERG Editor to update this file.
VERSION = 2
UNITS = ENGLISH
DESCRIPTION = Steady state
MINUTES PERCENT
[END COURSE HEADER]
[COURSE DATA]
; warmup
0.00	50
5.00	50
  ; the work
5.00	88
15.00	88
[END COURSE DATA]
";
    let imported = read_course(mrc, "Steady State and Fast Pedal Intervals", None).unwrap();
    assert_eq!(
        targets(&imported),
        [(Some(300), pct(50.0)), (Some(600), pct(88.0))]
    );
    assert!(imported.notes.is_empty());
}

#[test]
fn trainerroad_minutes_ftp_is_percent_of_ftp_on_one_line_or_two() {
    let one_line = "[COURSE HEADER]
VERSION = 0
UNITS = ENGLISH
DESCRIPTION = Laurel,77,30. Created by 1273.
FILE NAME = none
MINUTES	FTP
[END COURSE HEADER]

[COURSE DATA]
0	50
5	50
5	70
10	70
[END COURSE DATA]
";
    let two_lines = "
[COURSE HEADER]
VERSION = 0
UNITS = ENGLISH
DESCRIPTION = 2014 8DC - Stage 1,89,99. Created by 1273.
FILE NAME = none
MINUTES
FTP
[END COURSE HEADER]

[COURSE DATA]
0 47
1.36 49
[END COURSE DATA]
";
    assert_eq!(
        targets(&read_course(one_line, "Laurel", None).unwrap()),
        [(Some(300), pct(50.0)), (Some(300), pct(70.0))]
    );
    assert_eq!(
        targets(&read_course(two_lines, "Stage 1", None).unwrap()),
        [(Some(82), ramp(47.0, 49.0))]
    );
}

#[test]
fn course_text_before_the_data_isnt_read_as_header_lines() {
    let mrc = "[COURSE HEADER]
MINUTES PERCENT
[END COURSE HEADER]
[COURSE TEXT]
2\tMINUTES to go!\t8\t0
[END COURSE TEXT]
[COURSE DATA]
0 50
1 50
[END COURSE DATA]
";
    let imported = read_course(mrc, "x", None).unwrap();
    assert_eq!(targets(&imported), [(Some(60), pct(50.0))]);
}

#[test]
fn a_minutes_line_without_its_unit_is_an_error() {
    let err = |text: &str| read_course(text, "x", None).unwrap_err().to_string();
    assert_eq!(
        err("MINUTES\nGRADE\n[COURSE DATA]\n0 50\n1 50\n"),
        "line 1: \"MINUTES\": the next line must say PERCENT, FTP or WATTS"
    );
    assert_eq!(
        err("VERSION = 2\nMINUTES\n[END COURSE HEADER]\n[COURSE DATA]\n0 50\n1 50\n"),
        "line 2: \"MINUTES\": the next line must say PERCENT, FTP or WATTS"
    );
}

#[test]
fn a_point_that_isnt_two_numbers_is_an_error_with_its_line() {
    for point in [
        "5", "five 50", "5 fifty", "-1 50", "1 -50", "NaN 50", "1 inf",
    ] {
        let mrc = format!("MINUTES PERCENT\n[COURSE DATA]\n0 50\n{point}\n");

        assert_eq!(
            read_course(&mrc, "x", None),
            Err(ReadError::line(
                4,
                format!("\"{point}\" isn't a time in minutes and a power")
            )),
            "{point}"
        );
    }
}

#[test]
fn time_that_goes_back_is_an_error() {
    let mrc = "MINUTES PERCENT\n[COURSE DATA]\n0 50\n5 50\n4 60\n";
    assert_eq!(
        read_course(mrc, "x", None),
        Err(ReadError::line(5, "the time goes back"))
    );
}

#[test]
fn only_files_with_course_data_are_course_files() {
    assert!(is_course_file(MRC));
    assert!(!is_course_file("Warmup\n- 10m 50%\n"));
}

#[test]
fn the_example_workout_reads() {
    let text = include_str!("../../examples/workouts/ERG check.mrc");
    let imported = read_course(text, "ERG check", None).unwrap();
    assert_eq!(imported.workout.step_count(), 6);
    assert_eq!(imported.workout.seconds(), 15 * 60);
}

#[test]
fn an_mrc_written_out_reads_back_the_same() {
    let imported = read_course(MRC, "Sweet spot 2x10", None).unwrap();
    let (text, notes) = write_mrc(&imported.workout, 250).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert!(text.contains("FILE NAME = Sweet spot 2x10\n"), "{text}");
    assert!(text.contains("35.00\t50\n35.33\t30\n"), "{text}");

    let again = read_course(&text, "Sweet spot 2x10", None).unwrap();
    assert_eq!(again.workout, imported.workout);
}

#[test]
fn writing_mrc_flattens_repeats_and_says_what_it_leaves_out() {
    let mut hard = Step::seconds(20, pct(120.0));
    hard.cadence = Some(Cadence {
        low_rpm: 100,
        high_rpm: 110,
    });
    hard.cues.push("Spin fast".to_string());
    let workout = Workout::new(
        "Mixed",
        vec![
            Block::once(
                Some("Warmup"),
                vec![Step::seconds(60, Target::Steady(Power::Watts(125)))],
            ),
            Block {
                name: Some("Main Set".to_string()),
                repeat: 2,
                steps: vec![
                    hard,
                    Step::seconds(40, Target::Band(PowerRange::PercentFtp(50.0, 60.0))),
                ],
            },
        ],
    );

    let (text, notes) = write_mrc(&workout, 250).unwrap();

    assert_eq!(
        notes,
        [
            "Repeats are written out in full.",
            "Bands are written as their midpoint, which ERG holds.",
            "Cadence targets are left out.",
            "Cues are left out.",
            "Watts are written as % of an FTP of 250 W.",
        ]
    );
    let back = read_course(&text, "Mixed", None).unwrap();
    assert_eq!(
        targets(&back),
        [
            (Some(60), pct(50.0)),
            (Some(20), pct(120.0)),
            (Some(40), pct(55.0)),
            (Some(20), pct(120.0)),
            (Some(40), pct(55.0)),
        ]
    );
}

#[test]
fn lap_and_free_ride_steps_cant_be_written_as_mrc() {
    let lap = Workout::from_steps("L", vec![Step::lap(pct(60.0))]);
    assert_eq!(
        write_mrc(&lap, 200).unwrap_err(),
        "step 1 is open-ended (lap), which .mrc can't hold"
    );
    let free = Workout::from_steps(
        "F",
        vec![
            Step::seconds(60, pct(60.0)),
            Step::seconds(60, Target::FreeRide),
        ],
    );
    assert_eq!(
        write_mrc(&free, 200).unwrap_err(),
        "step 2 is a free ride, which .mrc can't hold"
    );
    let after_a_repeat = Workout::new(
        "R",
        vec![
            Block {
                name: None,
                repeat: 3,
                steps: vec![Step::seconds(60, pct(60.0))],
            },
            Block::once(None, vec![Step::seconds(60, Target::FreeRide)]),
        ],
    );
    assert_eq!(
        write_mrc(&after_a_repeat, 200).unwrap_err(),
        "step 2 is a free ride, which .mrc can't hold",
        "numbered as written, not as ridden"
    );
}

#[test]
fn the_committed_fixtures_read() {
    let endurance = include_str!("../../tests/fixtures/workouts/endurance.mrc");
    let imported = read_course(endurance, "endurance", None).unwrap();
    assert_eq!(
        targets(&imported),
        [
            (Some(600), pct(40.0)),
            (Some(2400), pct(65.0)),
            (Some(600), pct(55.0)),
        ]
    );
    assert_eq!(
        imported.workout.description,
        ["1 hour endurance ride at Zone 2"]
    );
    assert!(imported.notes[0].contains("Left out 3 coaching texts"));

    let threshold = include_str!("../../tests/fixtures/workouts/threshold.mrc");
    let imported = read_course(threshold, "threshold", None).unwrap();
    assert_eq!(imported.workout.seconds(), 70 * 60);
    assert_eq!(imported.workout.step_count(), 6);
}
