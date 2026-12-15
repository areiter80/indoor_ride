//! Tests for the FIT workout reader. The test file writer and several cases are adapted
//! from Fiets' `fit_workout.rs` tests (see `fit_workout.rs`).

use super::*;
use crate::recording::exporter_fit::calculate_crc;

mod mesg {
    pub const FILE_ID: u16 = 0;
    pub const WORKOUT: u16 = 26;
    pub const WORKOUT_STEP: u16 = 27;
}

fn read(file: &[u8]) -> Imported {
    read_fit_workout(file, "file").unwrap_or_else(|e| panic!("{e}"))
}

fn error(file: &[u8]) -> String {
    read_fit_workout(file, "file").unwrap_err().to_string()
}

fn pct(p: f64) -> Target {
    Target::Steady(Power::PercentFtp(p))
}

#[test]
fn reads_steps_with_power_in_percent_and_watts_cadence_and_notes() {
    let file = workout_file(
        Some("Over-unders"),
        &[
            timed(600_000, &[power(55, 65)]),
            timed(
                300_000,
                &[
                    power(1_250, 1_250),
                    secondary_cadence(90, 100),
                    notes("Stay  seated"),
                ],
            ),
            timed(60_000, &[open()]),
            timed(30_000, &[cadence(110, 110)]),
            timed(45_500, &[power(88, 88)]),
        ],
    );

    let imported = read(&file);

    assert_eq!(imported.workout.name, "Over-unders");
    assert!(imported.notes.is_empty(), "{:?}", imported.notes);
    let steps: Vec<Step> = imported.workout.steps().cloned().collect();
    let cadence = |low, high| {
        Some(Cadence {
            low_rpm: low,
            high_rpm: high,
        })
    };
    assert_eq!(
        steps,
        [
            Step::seconds(600, Target::Band(PowerRange::PercentFtp(55.0, 65.0))),
            Step {
                length: Length::Seconds(300),
                target: Target::Steady(Power::Watts(250)),
                cadence: cadence(90, 100),
                cues: vec!["Stay seated".to_string()],
            },
            Step::seconds(60, Target::FreeRide),
            Step {
                cadence: cadence(110, 110),
                ..Step::seconds(30, Target::FreeRide)
            },
            Step::seconds(46, pct(88.0)),
        ]
    );
}

#[test]
fn the_test_files_are_fit_files_another_reader_takes() {
    let file = workout_file(
        Some("Check"),
        &[timed(60_000, &[power(80, 90)]), repeat(0, 3)],
    );
    let steps = fitparser::from_bytes(&file)
        .unwrap()
        .iter()
        .filter(|m| m.kind() == MesgNum::WorkoutStep)
        .count();
    assert_eq!(steps, 2);
}

#[test]
fn a_lap_button_step_is_a_lap_step() {
    let file = workout_file(None, &[lap(&[power(50, 50)])]);
    let imported = read(&file);
    assert_eq!(
        imported.workout.name, "file",
        "no workout name: the fallback"
    );
    assert_eq!(
        imported.workout.steps().next().unwrap(),
        &Step::lap(pct(50.0))
    );
}

#[test]
fn a_repeat_step_makes_a_repeated_block_of_the_steps_from_the_one_it_names() {
    let file = workout_file(
        None,
        &[
            timed(600_000, &[power(50, 50)]),
            timed(120_000, &[power(120, 120)]),
            timed(60_000, &[power(50, 50)]),
            repeat(1, 4),
            timed(300_000, &[open()]),
        ],
    );

    let blocks = read(&file).workout.blocks;

    assert_eq!(
        blocks,
        [
            Block::once(None, vec![Step::seconds(600, pct(50.0))]),
            Block {
                name: None,
                repeat: 4,
                steps: vec![Step::seconds(120, pct(120.0)), Step::seconds(60, pct(50.0))],
            },
            Block::once(None, vec![Step::seconds(300, Target::FreeRide)]),
        ]
    );
}

#[test]
fn a_repeat_inside_a_repeat_is_written_out_and_a_single_run_is_no_repeat() {
    let file = workout_file(
        None,
        &[
            timed(30_000, &[power(150, 150)]),
            timed(30_000, &[power(50, 50)]),
            repeat(0, 2),
            timed(60_000, &[power(60, 60)]),
            repeat(0, 3),
            timed(10_000, &[power(70, 70)]),
            repeat(5, 1),
        ],
    );

    let imported = read(&file);

    let on_off = [Step::seconds(30, pct(150.0)), Step::seconds(30, pct(50.0))];
    assert_eq!(
        imported.workout.blocks,
        [
            Block {
                name: None,
                repeat: 3,
                steps: [&on_off[..], &on_off[..], &[Step::seconds(60, pct(60.0))]].concat(),
            },
            Block::once(None, vec![Step::seconds(10, pct(70.0))]),
        ]
    );
    assert_eq!(imported.notes.len(), 1);
    assert!(imported.notes[0].contains("written out"));
}

#[test]
fn a_single_run_keeps_the_repeats_inside_it() {
    let file = workout_file(
        None,
        &[
            timed(30_000, &[power(150, 150)]),
            repeat(0, 2),
            timed(60_000, &[power(60, 60)]),
            repeat(0, 1),
        ],
    );
    let imported = read(&file);
    assert_eq!(
        imported.workout.blocks,
        [
            Block {
                name: None,
                repeat: 2,
                steps: vec![Step::seconds(30, pct(150.0))],
            },
            Block::once(None, vec![Step::seconds(60, pct(60.0))]),
        ]
    );
    assert!(imported.notes.is_empty(), "{:?}", imported.notes);
}

#[test]
fn a_repeat_that_starts_inside_another_is_an_error() {
    let file = workout_file(
        None,
        &[
            timed(30_000, &[power(150, 150)]),
            timed(30_000, &[power(50, 50)]),
            repeat(0, 2),
            timed(60_000, &[power(60, 60)]),
            repeat(1, 2),
        ],
    );
    assert_eq!(
        error(&file),
        "step 5: it repeats from step 2, inside the repeat that ends at step 3; repeats \
         can't overlap"
    );
}

#[test]
fn a_repeat_of_no_earlier_step_or_no_times_is_an_error() {
    for (from, count) in [(1, 2), (5, 2), (0, 0), (0, 300)] {
        let file = workout_file(None, &[timed(60_000, &[open()]), repeat(from, count)]);
        let message = error(&file);
        assert!(
            message.starts_with(&format!(
                "step 2: it repeats from step {} {count} times",
                from + 1
            )),
            "from {from}, {count} times: {message}"
        );
    }
}

#[test]
fn what_cant_be_ridden_is_an_error_naming_the_step() {
    for (step, expected) in [
        (
            TestStep(vec![
                Field::enumeration(field::DURATION_TYPE, 1),
                Field::u32(field::DURATION_VALUE, 200_000),
            ]),
            "step 1: it lasts until a distance",
        ),
        (
            TestStep(vec![Field::enumeration(field::TARGET_TYPE, 2)]),
            "step 1: it doesn't say how long it lasts",
        ),
        (
            timed(60_000, &[Field::enumeration(field::TARGET_TYPE, 1)]),
            "step 1: it targets a heart rate",
        ),
        (
            timed(
                60_000,
                &[
                    Field::enumeration(field::TARGET_TYPE, 4),
                    Field::u32(field::TARGET_VALUE, 4),
                ],
            ),
            "step 1: it targets power zone 4",
        ),
        (
            timed(60_000, &[Field::enumeration(field::TARGET_TYPE, 4)]),
            "step 1: it has a power target without a power",
        ),
        (
            timed(60_000, &[power(90, 1_250)]),
            "step 1: its power range mixes % of FTP and watts",
        ),
        (timed(0, &[power(90, 90)]), "step 1: it lasts 0 seconds"),
    ] {
        let message = error(&workout_file(None, &[step]));
        assert!(message.starts_with(expected), "{expected}: {message}");
    }
}

#[test]
fn a_second_target_other_than_cadence_is_left_out_with_a_note() {
    let file = workout_file(
        None,
        &[timed(
            60_000,
            &[
                power(90, 90),
                Field::enumeration(field::SECONDARY_TARGET_TYPE, 1),
            ],
        )],
    );
    let imported = read(&file);
    assert_eq!(
        imported.notes,
        ["Left out step 1's second target (a heart rate)."]
    );
}

#[test]
fn an_activity_or_a_file_without_steps_is_not_a_workout() {
    let mut activity = FitTestWriter::default();
    activity.message(mesg::FILE_ID, &[Field::enumeration(0, 4)]);
    assert!(error(&activity.finish()).contains("isn't a workout"));
    assert_eq!(
        error(&workout_file(Some("Empty"), &[])),
        "the FIT file has no workout steps"
    );
}

#[test]
fn a_damaged_file_or_another_format_is_an_error() {
    let file = workout_file(None, &[timed(60_000, &[open()])]);
    let mut flipped = file.clone();
    flipped[20] ^= 0xFF;
    assert!(error(&flipped).starts_with("the FIT file can't be read"));
    assert!(error(&file[..file.len() - 5]).starts_with("the FIT file can't be read"));
    assert_eq!(error(b"<workout_file/>"), "the file isn't a FIT file");
}

#[test]
fn steps_are_ordered_by_their_index_and_big_endian_messages_are_read() {
    let mut writer = FitTestWriter {
        big_endian: true,
        ..FitTestWriter::default()
    };
    writer.message(mesg::FILE_ID, &[Field::enumeration(0, 5)]);
    for (index, percent) in [(1u16, 80u32), (0, 40)] {
        let mut fields = vec![Field::u16(field::MESSAGE_INDEX, index)];
        fields.extend(timed(60_000, &[power(percent, percent)]).0);
        writer.message(mesg::WORKOUT_STEP, &fields);
    }
    let steps: Vec<Target> = read(&writer.finish())
        .workout
        .steps()
        .map(|s| s.target)
        .collect();
    assert_eq!(steps, [pct(40.0), pct(80.0)]);
}

#[test]
fn any_bytes_after_a_fit_header_are_read_or_an_error_never_a_panic() {
    // A cheap stand-in for a fuzzer: every prefix of a real file, and some noise.
    let file = workout_file(Some("W"), &[timed(60_000, &[power(80, 90)]), repeat(0, 3)]);
    for end in 0..file.len() {
        let _ = read_fit_workout(&file[..end], "x");
    }
    let mut seed: u32 = 12345;
    for _ in 0..200 {
        let data: Vec<u8> = (0..120)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (seed >> 16) as u8
            })
            .collect();
        let writer = FitTestWriter {
            big_endian: false,
            data,
        };
        let _ = read_fit_workout(&writer.finish(), "x");
    }
}

/// A workout file: file_id, the workout message (if named) and the steps, indexed.
pub(crate) fn workout_file(name: Option<&str>, steps: &[TestStep]) -> Vec<u8> {
    let mut writer = FitTestWriter::default();
    writer.message(mesg::FILE_ID, &[Field::enumeration(0, 5)]);
    if let Some(name) = name {
        writer.message(mesg::WORKOUT, &[Field::text(8, name)]);
    }
    for (index, step) in steps.iter().enumerate() {
        let mut fields = vec![Field::u16(field::MESSAGE_INDEX, index as u16)];
        fields.extend(step.0.iter().cloned());
        writer.message(mesg::WORKOUT_STEP, &fields);
    }
    writer.finish()
}

pub(crate) struct TestStep(Vec<Field>);

pub(crate) fn timed(duration_ms: u32, target: &[Field]) -> TestStep {
    let mut fields = vec![
        Field::enumeration(field::DURATION_TYPE, 0),
        Field::u32(field::DURATION_VALUE, duration_ms),
    ];
    fields.extend(target.iter().cloned());
    TestStep(fields)
}

fn lap(target: &[Field]) -> TestStep {
    let mut fields = vec![Field::enumeration(field::DURATION_TYPE, 5)];
    fields.extend(target.iter().cloned());
    TestStep(fields)
}

fn repeat(from: u32, count: u32) -> TestStep {
    TestStep(vec![
        Field::enumeration(field::DURATION_TYPE, 6),
        Field::u32(field::DURATION_VALUE, from),
        Field::u32(field::TARGET_VALUE, count),
    ])
}

pub(crate) fn power(low: u32, high: u32) -> Field {
    Field::Range {
        target_type: 4,
        low,
        high,
        secondary: false,
    }
}

fn cadence(low: u32, high: u32) -> Field {
    Field::Range {
        target_type: 3,
        low,
        high,
        secondary: false,
    }
}

fn secondary_cadence(low: u32, high: u32) -> Field {
    Field::Range {
        target_type: 3,
        low,
        high,
        secondary: true,
    }
}

pub(crate) fn open() -> Field {
    Field::enumeration(field::TARGET_TYPE, 2)
}

fn notes(text: &str) -> Field {
    Field::text(field::NOTES, text)
}

/// A field as the test writer writes it.
#[derive(Debug, Clone)]
pub(crate) enum Field {
    Number {
        number: u8,
        size: u8,
        base: u8,
        value: u32,
    },
    Text {
        number: u8,
        text: String,
    },
    /// A target type with its custom range: three or four fields.
    Range {
        target_type: u8,
        low: u32,
        high: u32,
        secondary: bool,
    },
}

impl Field {
    fn enumeration(number: u8, value: u8) -> Field {
        Field::Number {
            number,
            size: 1,
            base: 0x00,
            value: u32::from(value),
        }
    }

    fn u16(number: u8, value: u16) -> Field {
        Field::Number {
            number,
            size: 2,
            base: 0x84,
            value: u32::from(value),
        }
    }

    fn u32(number: u8, value: u32) -> Field {
        Field::Number {
            number,
            size: 4,
            base: 0x86,
            value,
        }
    }

    fn text(number: u8, text: &str) -> Field {
        Field::Text {
            number,
            text: text.to_owned(),
        }
    }

    /// The plain fields this one stands for.
    fn expand(&self) -> Vec<Field> {
        match self {
            Field::Range {
                target_type,
                low,
                high,
                secondary: false,
            } => vec![
                Field::enumeration(field::TARGET_TYPE, *target_type),
                Field::u32(field::TARGET_VALUE, 0),
                Field::u32(field::CUSTOM_TARGET_LOW, *low),
                Field::u32(field::CUSTOM_TARGET_HIGH, *high),
            ],
            Field::Range {
                target_type,
                low,
                high,
                secondary: true,
            } => vec![
                Field::enumeration(field::SECONDARY_TARGET_TYPE, *target_type),
                Field::u32(field::SECONDARY_CUSTOM_TARGET_LOW, *low),
                Field::u32(field::SECONDARY_CUSTOM_TARGET_HIGH, *high),
            ],
            other => vec![other.clone()],
        }
    }
}

/// Writes each message with its own definition, local type 0.
#[derive(Default)]
struct FitTestWriter {
    big_endian: bool,
    data: Vec<u8>,
}

impl FitTestWriter {
    fn message(&mut self, global: u16, fields: &[Field]) {
        let fields: Vec<Field> = fields.iter().flat_map(Field::expand).collect();
        self.data.extend([0x40, 0, u8::from(self.big_endian)]);
        if self.big_endian {
            self.data.extend(global.to_be_bytes());
        } else {
            self.data.extend(global.to_le_bytes());
        }
        self.data.push(fields.len() as u8);
        for field in &fields {
            match field {
                Field::Number {
                    number, size, base, ..
                } => self.data.extend([*number, *size, *base]),
                Field::Text { number, text } => {
                    self.data.extend([*number, text.len() as u8 + 1, 0x07])
                }
                Field::Range { .. } => unreachable!("expanded"),
            }
        }
        self.data.push(0);
        for field in &fields {
            match field {
                Field::Number { size, value, .. } => {
                    let size = usize::from(*size);
                    if self.big_endian {
                        self.data.extend(&value.to_be_bytes()[4 - size..]);
                    } else {
                        self.data.extend(&value.to_le_bytes()[..size]);
                    }
                }
                Field::Text { text, .. } => {
                    self.data.extend(text.as_bytes());
                    self.data.push(0);
                }
                Field::Range { .. } => unreachable!("expanded"),
            }
        }
    }

    fn finish(self) -> Vec<u8> {
        let mut file = vec![14, 0x10];
        file.extend(2_132u16.to_le_bytes());
        file.extend((self.data.len() as u32).to_le_bytes());
        file.extend(b".FIT");
        let header_crc = calculate_crc(&file);
        file.extend(header_crc.to_le_bytes());
        file.extend(&self.data);
        let file_crc = calculate_crc(&file);
        file.extend(file_crc.to_le_bytes());
        file
    }
}
