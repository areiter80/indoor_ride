//! Unit tests for workout parsers.
//!
//! T055: Unit test for .mrc parsing

use rustride::workouts::parser_mrc::parse_mrc;
use rustride::workouts::types::{PowerTarget, WorkoutFormat};

/// Sample MRC workout for testing.
const SAMPLE_MRC: &str = r#"[COURSE HEADER]
VERSION = 2
UNITS = ENGLISH
DESCRIPTION = Test MRC Workout
FILE NAME = test_workout
MINUTES PERCENT
[END COURSE HEADER]
[COURSE DATA]
0.00    50
5.00    50
5.00    75
10.00   75
10.00   100
15.00   100
15.00   50
20.00   50
[END COURSE DATA]
[COURSE TEXT]
0.00    "Warmup"
5.00    "Zone 3"
10.00   "Threshold"
15.00   "Cooldown"
[END COURSE TEXT]"#;

// MRC Parser Tests

#[test]
fn test_parse_mrc_basic() {
    let workout = parse_mrc(SAMPLE_MRC).expect("Should parse MRC workout");

    assert_eq!(workout.name, "test_workout");
    assert_eq!(workout.description.as_deref(), Some("Test MRC Workout"));
    assert_eq!(workout.source_format, Some(WorkoutFormat::Mrc));
    assert!(!workout.segments.is_empty());
}

#[test]
fn test_parse_mrc_segments() {
    let workout = parse_mrc(SAMPLE_MRC).expect("Should parse MRC workout");

    // Should have 4 segments based on the course data
    // 0-5min: 50%, 5-10min: 75%, 10-15min: 100%, 15-20min: 50%
    assert_eq!(workout.segments.len(), 4);

    // Check first segment
    let first = &workout.segments[0];
    assert_eq!(first.duration_seconds, 300); // 5 minutes

    // Check power targets are percent FTP
    match &first.power_target {
        PowerTarget::PercentFtp { percent } => {
            assert_eq!(*percent, 50);
        }
        _ => panic!("Expected PercentFtp"),
    }
}

#[test]
fn test_parse_mrc_total_duration() {
    let workout = parse_mrc(SAMPLE_MRC).expect("Should parse MRC workout");

    // 20 minutes = 1200 seconds
    assert_eq!(workout.total_duration_seconds, 1200);
}

#[test]
fn test_parse_mrc_text_events() {
    let workout = parse_mrc(SAMPLE_MRC).expect("Should parse MRC workout");

    // First segment should have "Warmup" text
    assert_eq!(workout.segments[0].text_event.as_deref(), Some("Warmup"));
}

#[test]
fn test_parse_mrc_empty() {
    let empty_mrc = r#"[COURSE HEADER]
VERSION = 2
[END COURSE HEADER]
[COURSE DATA]
[END COURSE DATA]"#;

    let result = parse_mrc(empty_mrc);
    assert!(result.is_err());
}

#[test]
fn test_parse_mrc_invalid_format() {
    let invalid = "random text that is not MRC format";
    let result = parse_mrc(invalid);
    assert!(result.is_err());
}
