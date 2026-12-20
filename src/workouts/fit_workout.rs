//! Reads FIT workout files, the format Garmin, Wahoo and TrainingPeaks write structured
//! workouts in: a `workout` message with the name and a `workout_step` per step. A step
//! lasts a time or until the lap button, and targets a power (in % of FTP, or watts +
//! 1000), a cadence or nothing; a repeat step runs the steps from an earlier one again.
//!
//! Decoding is `fitparser`'s. Which fields matter, and how repeats work, follow Fiets'
//! `fit_workout.rs` (https://github.com/lyynsch/fiets, commit `1cf6eaa`, MIT license in
//! `FIETS-LICENSE`), which this reader started from. Unlike Fiets it keeps power ranges as
//! bands and watts as watts, reads lap-button steps as lap steps and step notes as cues,
//! and names what it can't read instead of guessing.

use std::collections::HashSet;

use fitparser::de::{from_bytes_with_options, DecodeOption};
use fitparser::profile::MesgNum;
use fitparser::{FitDataRecord, Value};

use crate::workouts::course::Imported;
use crate::workouts::types::{
    Block, Cadence, Length, Power, PowerRange, ReadError, Step, Target, Workout, MAX_REPEAT,
};

/// The FIT `file` enum's workout.
const FILE_WORKOUT: f64 = 5.0;
/// A custom power target from this up is watts + 1000; below it, % of FTP.
const WATTS_OFFSET: f64 = 1000.0;
/// The step number in a `message_index`; the top bits are flags.
const MESSAGE_INDEX_MASK: u32 = 0x0FFF;

mod field {
    pub const FILE_TYPE: u8 = 0;
    pub const WORKOUT_NAME: u8 = 8;
    pub const MESSAGE_INDEX: u8 = 254;
    pub const DURATION_TYPE: u8 = 1;
    pub const DURATION_VALUE: u8 = 2;
    pub const TARGET_TYPE: u8 = 3;
    pub const TARGET_VALUE: u8 = 4;
    pub const CUSTOM_TARGET_LOW: u8 = 5;
    pub const CUSTOM_TARGET_HIGH: u8 = 6;
    pub const NOTES: u8 = 8;
    pub const SECONDARY_TARGET_TYPE: u8 = 19;
    pub const SECONDARY_CUSTOM_TARGET_LOW: u8 = 21;
    pub const SECONDARY_CUSTOM_TARGET_HIGH: u8 = 22;
}

/// The FIT `wkt_step_duration` enum, as far as this reader goes.
mod duration {
    pub const TIME: u32 = 0;
    pub const OPEN: u32 = 5;
    pub const REPEAT_UNTIL_STEPS_COMPLETE: u32 = 6;
}

/// The FIT `wkt_step_target` enum.
mod target {
    pub const SPEED: u32 = 0;
    pub const HEART_RATE: u32 = 1;
    pub const OPEN: u32 = 2;
    pub const CADENCE: u32 = 3;
    pub const POWER: u32 = 4;
    pub const GRADE: u32 = 5;
    pub const RESISTANCE: u32 = 6;
    pub const POWER_3S: u32 = 7;
    pub const POWER_10S: u32 = 8;
    pub const POWER_30S: u32 = 9;
    pub const POWER_LAP: u32 = 10;
}

/// Whether `bytes` start with a FIT file header.
pub fn is_fit_file(bytes: &[u8]) -> bool {
    bytes.get(8..12) == Some(b".FIT")
}

/// Reads a FIT workout file. The workout's name is the one in the file, or `fallback_name`
/// (the file name). Power ranges are bands, which ERG rides at their midpoint; nested
/// repeats are written out in the outer one, with a note.
pub fn read_fit_workout(bytes: &[u8], fallback_name: &str) -> Result<Imported, ReadError> {
    if !is_fit_file(bytes) {
        return Err(ReadError::File("the file isn't a FIT file".to_string()));
    }
    let options = HashSet::from([
        DecodeOption::ReturnNumericEnumValues,
        DecodeOption::UseGenericSubFieldName,
    ]);
    let records = from_bytes_with_options(bytes, &options)
        .map_err(|e| ReadError::File(format!("the FIT file can't be read: {e}")))?;

    if let Some(file_type) = records
        .iter()
        .find(|r| r.kind() == MesgNum::FileId)
        .and_then(|r| number(r, field::FILE_TYPE))
    {
        if file_type != FILE_WORKOUT {
            return Err(ReadError::File(format!(
                "the FIT file isn't a workout (its file type is {file_type}{})",
                if file_type == 4.0 {
                    ", an activity"
                } else {
                    ""
                }
            )));
        }
    }
    let name = records
        .iter()
        .find(|r| r.kind() == MesgNum::Workout)
        .and_then(|r| text(r, field::WORKOUT_NAME))
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| fallback_name.to_string());

    let mut steps: Vec<(u32, &FitDataRecord)> = records
        .iter()
        .filter(|r| r.kind() == MesgNum::WorkoutStep)
        .enumerate()
        .map(|(position, step)| {
            let index = number(step, field::MESSAGE_INDEX)
                .map_or(position as u32, |i| i as u32 & MESSAGE_INDEX_MASK);
            (index, step)
        })
        .collect();
    if steps.is_empty() {
        return Err(ReadError::File(
            "the FIT file has no workout steps".to_string(),
        ));
    }
    steps.sort_by_key(|&(index, _)| index);

    let mut reader = Steps::default();
    for (index, step) in steps {
        reader.step(index, step)?;
    }
    let (blocks, notes) = reader.finish();
    let workout = Workout {
        name,
        description: Vec::new(),
        blocks,
    };
    workout.check()?;
    Ok(Imported { workout, notes })
}

/// A step, or a repeat of steps, with the indexes of the steps it covers.
#[derive(Debug)]
enum Item {
    Step(u32, Step),
    Repeat {
        /// The first step repeated.
        first: u32,
        /// The repeat step itself.
        last: u32,
        count: u32,
        steps: Vec<Step>,
    },
}

impl Item {
    fn first(&self) -> u32 {
        match self {
            Item::Step(index, _) | Item::Repeat { first: index, .. } => *index,
        }
    }

    fn last(&self) -> u32 {
        match self {
            Item::Step(index, _) | Item::Repeat { last: index, .. } => *index,
        }
    }
}

#[derive(Debug, Default)]
struct Steps {
    items: Vec<Item>,
    notes: Vec<String>,
}

impl Steps {
    fn step(&mut self, index: u32, step: &FitDataRecord) -> Result<(), ReadError> {
        // Steps are numbered from 1 for the rider.
        let number = index + 1;
        let error = |message: String| ReadError::File(format!("step {number}: {message}"));
        let duration_type = number_of(step, field::DURATION_TYPE);
        let length = match duration_type {
            Some(duration::TIME) => {
                let seconds = self::number(step, field::DURATION_VALUE)
                    .ok_or_else(|| error("it lasts a time it doesn't give".to_string()))?;
                Length::Seconds(seconds.round().clamp(0.0, f64::from(u32::MAX)) as u32)
            }
            Some(duration::OPEN) => Length::Lap,
            Some(duration::REPEAT_UNTIL_STEPS_COMPLETE) => {
                let from = number_of(step, field::DURATION_VALUE);
                let count = number_of(step, field::TARGET_VALUE).unwrap_or(0);
                return self.repeat(index, from, count).map_err(error);
            }
            None => return Err(error("it doesn't say how long it lasts".to_string())),
            Some(other) => {
                return Err(error(format!(
                    "it lasts until {}; only time and lap-button steps are supported",
                    duration_name(other)
                )))
            }
        };
        let (target, cadence) = self.target(number, step).map_err(error)?;
        let cues = text(step, field::NOTES)
            .map(|notes| notes.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|notes| !notes.is_empty())
            .into_iter()
            .collect();
        let step = Step {
            length,
            target,
            cadence,
            cues,
        };
        step.check().map_err(error)?;
        self.items.push(Item::Step(index, step));
        Ok(())
    }

    /// The step's target and cadence.
    fn target(
        &mut self,
        number: u32,
        step: &FitDataRecord,
    ) -> Result<(Target, Option<Cadence>), String> {
        let secondary = number_of(step, field::SECONDARY_TARGET_TYPE);
        let mut cadence = match secondary {
            Some(target::CADENCE) => cadence_range(
                step,
                field::SECONDARY_CUSTOM_TARGET_LOW,
                field::SECONDARY_CUSTOM_TARGET_HIGH,
            ),
            None | Some(target::OPEN) => None,
            Some(other) => {
                self.notes.push(format!(
                    "Left out step {number}'s second target ({}).",
                    target_name(other)
                ));
                None
            }
        };
        let target = match number_of(step, field::TARGET_TYPE) {
            None | Some(target::OPEN) => Target::FreeRide,
            Some(target::CADENCE) => {
                cadence = cadence_range(step, field::CUSTOM_TARGET_LOW, field::CUSTOM_TARGET_HIGH);
                Target::FreeRide
            }
            Some(
                target::POWER
                | target::POWER_3S
                | target::POWER_10S
                | target::POWER_30S
                | target::POWER_LAP,
            ) => power(step)?,
            Some(other) => {
                return Err(format!(
                    "it targets {}; only power, cadence and open targets are supported",
                    target_name(other)
                ))
            }
        };
        Ok((target, cadence))
    }

    /// Groups the steps from index `from` up to the repeat step at `index` into a repeat,
    /// ridden `count` times. A repeat among them is written out. One run needs no repeat,
    /// so the steps stay as they are.
    fn repeat(&mut self, index: u32, from: Option<u32>, count: u32) -> Result<(), String> {
        let invalid = || {
            format!(
                "it repeats from step {} {count} times; a repeat goes back to an earlier step, \
                 1 to {MAX_REPEAT} times",
                from.map_or("?".to_string(), |f| (f + 1).to_string())
            )
        };
        let from = from.filter(|&from| from < index).ok_or_else(invalid)?;
        if !(1..=MAX_REPEAT).contains(&count) {
            return Err(invalid());
        }
        let start = self
            .items
            .iter()
            .position(|item| item.first() >= from)
            .unwrap_or(self.items.len());
        if let Some(before) = start.checked_sub(1).map(|i| &self.items[i]) {
            if before.last() >= from {
                return Err(format!(
                    "it repeats from step {}, inside the repeat that ends at step {}; repeats \
                     can't overlap",
                    from + 1,
                    before.last() + 1
                ));
            }
        }
        if start == self.items.len() {
            return Err(invalid());
        }
        if count == 1 {
            return Ok(());
        }
        let group: Vec<Item> = self.items.drain(start..).collect();
        let first = group[0].first();
        let mut steps = Vec::new();
        for item in group {
            match item {
                Item::Step(_, step) => steps.push(step),
                Item::Repeat {
                    count: inner,
                    steps: inner_steps,
                    ..
                } => {
                    if !self.notes.iter().any(|n| n.starts_with("Repeats inside")) {
                        self.notes.push(
                            "Repeats inside repeats are written out, since a workout has one \
                             level of repeats."
                                .to_string(),
                        );
                    }
                    for _ in 0..inner {
                        steps.extend(inner_steps.iter().cloned());
                    }
                }
            }
        }
        self.items.push(Item::Repeat {
            first,
            last: index,
            count,
            steps,
        });
        Ok(())
    }

    /// Steps next to each other become one block, each repeat a block of its own.
    fn finish(self) -> (Vec<Block>, Vec<String>) {
        let mut blocks: Vec<Block> = Vec::new();
        let mut loose: Vec<Step> = Vec::new();
        for item in self.items {
            match item {
                Item::Step(_, step) => loose.push(step),
                Item::Repeat { count, steps, .. } => {
                    if !loose.is_empty() {
                        blocks.push(Block::once(None, std::mem::take(&mut loose)));
                    }
                    blocks.push(Block {
                        name: None,
                        repeat: count,
                        steps,
                    });
                }
            }
        }
        if !loose.is_empty() {
            blocks.push(Block::once(None, loose));
        }
        (blocks, self.notes)
    }
}

/// A power target: steady when its range is one value, else a band. Zones aren't
/// supported.
fn power(step: &FitDataRecord) -> Result<Target, String> {
    if let Some(zone) = number_of(step, field::TARGET_VALUE).filter(|&zone| zone != 0) {
        return Err(format!(
            "it targets power zone {zone}; zones aren't supported yet, so give % of FTP or \
             watts"
        ));
    }
    let low = number(step, field::CUSTOM_TARGET_LOW);
    let high = number(step, field::CUSTOM_TARGET_HIGH);
    let (low, high) = match (low, high) {
        (Some(low), Some(high)) => (low.min(high), low.max(high)),
        (Some(one), None) | (None, Some(one)) => (one, one),
        (None, None) => return Err("it has a power target without a power".to_string()),
    };
    let watts = |value: f64| (value >= WATTS_OFFSET).then(|| (value - WATTS_OFFSET).round());
    match (watts(low), watts(high)) {
        (Some(low), Some(high)) => {
            let (low, high) = (to_u16(low)?, to_u16(high)?);
            Ok(if low == high {
                Target::Steady(Power::Watts(low))
            } else {
                Target::Band(PowerRange::Watts(low, high))
            })
        }
        (None, None) => Ok(if low == high {
            Target::Steady(Power::PercentFtp(low))
        } else {
            Target::Band(PowerRange::PercentFtp(low, high))
        }),
        _ => Err(format!(
            "its power range mixes % of FTP and watts ({low} to {high})"
        )),
    }
}

fn to_u16(watts: f64) -> Result<u16, String> {
    if (0.0..=f64::from(u16::MAX)).contains(&watts) {
        Ok(watts as u16)
    } else {
        Err(format!("{watts} W isn't a power"))
    }
}

/// A cadence range from two fields, or None if it has neither or isn't one.
fn cadence_range(step: &FitDataRecord, low: u8, high: u8) -> Option<Cadence> {
    let rpm = |value: f64| {
        u8::try_from(value.round() as i64)
            .ok()
            .filter(|&rpm| rpm > 0)
    };
    let low = number(step, low).and_then(rpm);
    let high = number(step, high).and_then(rpm);
    let (low, high) = match (low, high) {
        (Some(low), Some(high)) => (low.min(high), low.max(high)),
        (Some(one), None) | (None, Some(one)) => (one, one),
        (None, None) => return None,
    };
    Some(Cadence {
        low_rpm: low,
        high_rpm: high,
    })
}

/// A numeric field's value.
fn number(record: &FitDataRecord, number: u8) -> Option<f64> {
    let field = record.fields().iter().find(|f| f.number() == number)?;
    match field.value() {
        Value::Byte(v) | Value::Enum(v) | Value::UInt8(v) | Value::UInt8z(v) => Some(f64::from(*v)),
        Value::SInt8(v) => Some(f64::from(*v)),
        Value::UInt16(v) | Value::UInt16z(v) => Some(f64::from(*v)),
        Value::SInt16(v) => Some(f64::from(*v)),
        Value::UInt32(v) | Value::UInt32z(v) => Some(f64::from(*v)),
        Value::SInt32(v) => Some(f64::from(*v)),
        Value::UInt64(v) | Value::UInt64z(v) => Some(*v as f64),
        Value::SInt64(v) => Some(*v as f64),
        Value::Float32(v) => Some(f64::from(*v)),
        Value::Float64(v) => Some(*v),
        _ => None,
    }
}

/// A field that holds a whole number, e.g. an enum.
fn number_of(record: &FitDataRecord, field: u8) -> Option<u32> {
    number(record, field)
        .filter(|v| *v >= 0.0 && v.fract() == 0.0 && *v <= f64::from(u32::MAX))
        .map(|v| v as u32)
}

fn text(record: &FitDataRecord, number: u8) -> Option<String> {
    let field = record.fields().iter().find(|f| f.number() == number)?;
    match field.value() {
        Value::String(text) => Some(text.clone()),
        _ => None,
    }
}

fn duration_name(duration_type: u32) -> String {
    match duration_type {
        1 => "a distance".to_string(),
        2 | 3 => "a heart rate".to_string(),
        4 => "some calories".to_string(),
        14..=17 => "a power".to_string(),
        other => format!("something this reader doesn't know (type {other})"),
    }
}

fn target_name(target_type: u32) -> String {
    match target_type {
        target::SPEED => "a speed".to_string(),
        target::HEART_RATE => "a heart rate".to_string(),
        target::GRADE => "a grade".to_string(),
        target::RESISTANCE => "a resistance".to_string(),
        target::CADENCE => "a cadence".to_string(),
        other => format!("something this reader doesn't know (type {other})"),
    }
}

#[cfg(test)]
#[path = "fit_workout_tests.rs"]
pub(crate) mod tests;
