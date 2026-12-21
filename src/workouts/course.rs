//! CompuTrainer course files: `.mrc` (powers in % of FTP) and `.erg` (powers in watts).
//!
//! Both are text: a `[COURSE HEADER]` whose column line names the units (`MINUTES PERCENT`
//! or `MINUTES WATTS`; TrainerRoad also writes `MINUTES FTP`, percent of FTP, sometimes
//! with the unit on the next line), then `[COURSE DATA]`, one point per line: time in minutes and a
//! power. Two points at the same time are a step change; two points with different powers
//! are a ramp between them. A line starting with `;` is a comment (PerfPRO Studio, which
//! TrainerRoad's files pass through, writes one into the header) and is skipped.
//!
//! Reading is adapted from Fiets' `erg.rs` (https://github.com/lyynsch/fiets, commit
//! `1cf6eaa`, MIT license in `FIETS-LICENSE`, Copyright (c) 2023-2026 Lyn and the Fiets
//! contributors). Changes: it builds this app's `Workout`, reports errors with this app's
//! `ReadError`, keeps percentages instead of fractions, refuses header lines it can't read,
//! asks for an FTP instead of using the rider's, leaves `[COURSE TEXT]` out with a
//! note, and skips `;` comment lines.

use crate::workouts::types::{Length, Power, PowerRange, ReadError, Step, Target, Workout};

/// A workout read from a file, with anything the reader left out or changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub workout: Workout,
    /// For the rider: what didn't come across, e.g. coaching text.
    pub notes: Vec<String>,
}

/// What the course data's powers are.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Units {
    Percent,
    /// Watts, and the FTP to turn them into % of FTP.
    Watts(f64),
}

/// Whether `text` is a course file rather than another format.
pub fn is_course_file(text: &str) -> bool {
    text.lines()
        .any(|line| line.trim().eq_ignore_ascii_case("[COURSE DATA]"))
}

/// Reads an `.mrc` or `.erg` file. `name` is the workout's name (the file name); the
/// header's `DESCRIPTION` becomes its description. Watts become % of the FTP the header
/// gives (`FTP = 250`), which is what the file's author meant, or else of `ftp_for_watts`,
/// which the rider chose; with neither, the result is `ReadError::NeedsFtp`.
///
/// Times are rounded to whole seconds (files write minutes with two decimals, so 0.33 min
/// is the 20 s it stands for) and percentages to two decimals.
pub fn read_course(
    text: &str,
    name: &str,
    ftp_for_watts: Option<u16>,
) -> Result<Imported, ReadError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.lines().collect();
    let data_start = lines
        .iter()
        .position(|line| line.trim().eq_ignore_ascii_case("[COURSE DATA]"))
        .ok_or_else(|| ReadError::File("the file has no [COURSE DATA] section".to_string()))?;
    let header = header(&lines[..data_start])?;

    let units = match header.units {
        Some(Units::Percent) => Units::Percent,
        Some(Units::Watts(_)) => match (header.ftp, ftp_for_watts) {
            (Some(ftp), _) => Units::Watts(ftp),
            (None, Some(ftp)) if ftp > 0 => Units::Watts(f64::from(ftp)),
            _ => return Err(ReadError::NeedsFtp),
        },
        None => {
            return Err(ReadError::File(
                "the header doesn't say whether powers are in percent or watts (a \
                 MINUTES PERCENT or MINUTES WATTS line)"
                    .to_string(),
            ))
        }
    };

    let (points, data_end) = points(&lines, data_start)?;
    let steps = steps(&points, units);
    if steps.is_empty() {
        return Err(ReadError::File(
            "the course data has no steps (it needs two points at different times)".to_string(),
        ));
    }
    let mut notes = Vec::new();
    let texts = course_texts(&lines[data_end..]);
    if texts > 0 {
        notes.push(format!(
            "Left out {texts} coaching text{} from [COURSE TEXT]; add cues to the workout \
             if you want them.",
            if texts == 1 { "" } else { "s" }
        ));
    }
    let mut workout = Workout::from_steps(name, steps);
    workout.description = header.description.into_iter().collect();
    workout.check()?;
    Ok(Imported { workout, notes })
}

/// What the header says.
#[derive(Debug, Default)]
struct Header {
    units: Option<Units>,
    ftp: Option<f64>,
    description: Option<String>,
}

/// Reads the header's `KEY = value` lines and its column line. Section tags, blank lines,
/// `;` comments and other sections (such as `[COURSE TEXT]`) are skipped; any other line
/// is an error.
fn header(lines: &[&str]) -> Result<Header, ReadError> {
    let mut header = Header::default();
    // The line of a `MINUTES` with its unit on the next line (`MINUTES` then `FTP`).
    let mut unit_next: Option<usize> = None;
    // Inside another section before the data, such as `[COURSE TEXT]`: not header lines.
    let mut other_section = false;
    for (index, line) in lines.iter().enumerate() {
        let line = line.trim();
        let upper = line.to_ascii_uppercase();
        if line.starts_with('[') {
            other_section = upper != "[COURSE HEADER]" && !upper.starts_with("[END");
            continue;
        }
        if line.is_empty() || is_comment(line) || other_section {
            continue;
        }
        if let Some(minutes_line) = unit_next.take() {
            match unit_named(&upper) {
                Some(units) => {
                    header.units = Some(units);
                    continue;
                }
                None => return Err(no_unit_after(minutes_line)),
            }
        }
        if upper.starts_with("MINUTES") {
            match upper.split_whitespace().nth(1) {
                None => unit_next = Some(index),
                Some(word) => {
                    header.units = Some(unit_named(word).ok_or_else(|| {
                        ReadError::line(
                            index + 1,
                            format!("\"{line}\": the powers must be PERCENT, FTP or WATTS"),
                        )
                    })?);
                }
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(ReadError::line(
                index + 1,
                format!("\"{line}\" isn't a KEY = value header line"),
            ));
        };
        let value = value.trim();
        match key.trim().to_ascii_uppercase().as_str() {
            "DESCRIPTION" if !value.is_empty() => header.description = Some(value.to_string()),
            "FTP" => {
                let ftp = value
                    .parse::<f64>()
                    .ok()
                    .filter(|ftp| ftp.is_finite() && *ftp > 0.0)
                    .ok_or_else(|| {
                        ReadError::line(index + 1, format!("\"{value}\" isn't an FTP in watts"))
                    })?;
                header.ftp = Some(ftp);
            }
            // VERSION, UNITS, FILE NAME and the like say nothing the workout needs.
            _ => {}
        }
    }
    match unit_next {
        Some(minutes_line) => Err(no_unit_after(minutes_line)),
        None => Ok(header),
    }
}

/// The powers' unit from the column line's second word. `FTP` (TrainerRoad's exports) is
/// percent of FTP, like `PERCENT`: its files hold 40 to 150 for a workout's steps.
fn unit_named(word: &str) -> Option<Units> {
    match word {
        "PERCENT" | "FTP" => Some(Units::Percent),
        "WATTS" => Some(Units::Watts(0.0)),
        _ => None,
    }
}

/// A `MINUTES` line on its own (at `index`) without its unit on the next line.
fn no_unit_after(index: usize) -> ReadError {
    ReadError::line(
        index + 1,
        "\"MINUTES\": the next line must say PERCENT, FTP or WATTS",
    )
}

/// A whole-line comment, as course files write them: `; Edited with …`.
fn is_comment(line: &str) -> bool {
    line.starts_with(';')
}

/// The points from the line after `[COURSE DATA]` up to the next section tag, each as
/// whole seconds and its power, and the index of the line where they stopped. Blank lines
/// and `;` comments are skipped and a third column is ignored.
fn points(lines: &[&str], data_start: usize) -> Result<(Vec<(u32, f64)>, usize), ReadError> {
    let mut points: Vec<(u32, f64)> = Vec::new();
    for (index, line) in lines.iter().enumerate().skip(data_start + 1) {
        let line = line.trim();
        if line.starts_with('[') {
            return Ok((points, index));
        }
        if line.is_empty() || is_comment(line) {
            continue;
        }
        let number = index + 1;
        let invalid = || {
            ReadError::line(
                number,
                format!("\"{line}\" isn't a time in minutes and a power"),
            )
        };
        let mut columns = line.split_whitespace().map(str::parse::<f64>);
        let (Some(Ok(minutes)), Some(Ok(power))) = (columns.next(), columns.next()) else {
            return Err(invalid());
        };
        if !minutes.is_finite() || minutes < 0.0 || !power.is_finite() || power < 0.0 {
            return Err(invalid());
        }
        let seconds = (minutes * 60.0).round();
        if seconds > f64::from(u32::MAX) {
            return Err(invalid());
        }
        let seconds = seconds as u32;
        if points.last().is_some_and(|&(last, _)| seconds < last) {
            return Err(ReadError::line(number, "the time goes back"));
        }
        points.push((seconds, power));
    }
    Ok((points, lines.len()))
}

/// A step from each point to the next one at a later time: steady when both powers are the
/// same, else a ramp. Steady steps next to each other at the same power are one step.
fn steps(points: &[(u32, f64)], units: Units) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    for pair in points.windows(2) {
        let [(start, from), (end, to)] = *pair else {
            continue;
        };
        let seconds = end - start;
        if seconds == 0 {
            continue;
        }
        let (from, to) = (percent(from, units), percent(to, units));
        if from != to {
            steps.push(Step::seconds(
                seconds,
                Target::Ramp(PowerRange::PercentFtp(from, to)),
            ));
            continue;
        }
        if let Some(last) = steps.last_mut() {
            if let (Length::Seconds(last_seconds), Target::Steady(Power::PercentFtp(power))) =
                (last.length, last.target)
            {
                if power == from {
                    last.length = Length::Seconds(last_seconds + seconds);
                    continue;
                }
            }
        }
        steps.push(Step::seconds(
            seconds,
            Target::Steady(Power::PercentFtp(from)),
        ));
    }
    steps
}

/// A course power as % of FTP, to two decimals.
fn percent(power: f64, units: Units) -> f64 {
    let percent = match units {
        Units::Percent => power,
        Units::Watts(ftp) => power / ftp * 100.0,
    };
    (percent * 100.0).round() / 100.0
}

/// How many text lines the `[COURSE TEXT]` section in `lines` has.
fn course_texts(lines: &[&str]) -> usize {
    let mut in_text = false;
    let mut count = 0;
    for line in lines {
        let line = line.trim();
        if line.starts_with('[') {
            in_text = line.eq_ignore_ascii_case("[COURSE TEXT]");
        } else if in_text && !line.is_empty() {
            count += 1;
        }
    }
    count
}

/// Writes `workout` as an `.mrc` file, with watts turned into % of `ftp_watts`. Returns
/// the text and notes on what `.mrc` can't hold (cadence, cues, repeats, bands).
///
/// Lap and free-ride steps have no `.mrc` form, so a workout with one is an error.
pub fn write_mrc(workout: &Workout, ftp_watts: u16) -> Result<(String, Vec<String>), String> {
    workout.check().map_err(|e| e.to_string())?;
    // Steps are numbered as written, as in every other message about a step.
    for (index, step) in workout.blocks.iter().flat_map(|b| &b.steps).enumerate() {
        let number = index + 1;
        if step.length == Length::Lap {
            return Err(format!(
                "step {number} is open-ended (lap), which .mrc can't hold"
            ));
        }
        if step.target == Target::FreeRide {
            return Err(format!(
                "step {number} is a free ride, which .mrc can't hold"
            ));
        }
    }
    let mut notes = Vec::new();
    let mut data = String::new();
    let mut at = 0u32;
    let mut last: Option<(u32, f64)> = None;
    let mut point = |data: &mut String, seconds: u32, percent: f64| {
        if last != Some((seconds, percent)) {
            data.push_str(&format!(
                "{:.2}\t{}\n",
                f64::from(seconds) / 60.0,
                round2(percent)
            ));
            last = Some((seconds, percent));
        }
    };
    let as_percent = |power: Power| match power {
        Power::PercentFtp(p) => p,
        Power::Watts(w) => f64::from(w) / f64::from(ftp_watts.max(1)) * 100.0,
    };
    let (mut bands, mut cadences, mut cues) = (false, false, false);
    for step in workout.steps() {
        let Length::Seconds(seconds) = step.length else {
            return Err("a step is open-ended (lap), which .mrc can't hold".to_string());
        };
        let (from, to) = match step.target {
            Target::Steady(power) => (as_percent(power), as_percent(power)),
            Target::Band(range) => {
                bands = true;
                let (low, high) = range.ends();
                let mid = (as_percent(low) + as_percent(high)) / 2.0;
                (mid, mid)
            }
            Target::Ramp(range) => {
                let (from, to) = range.ends();
                (as_percent(from), as_percent(to))
            }
            Target::FreeRide => {
                return Err("a step is a free ride, which .mrc can't hold".to_string())
            }
        };
        cadences |= step.cadence.is_some();
        cues |= !step.cues.is_empty();
        point(&mut data, at, from);
        at += seconds;
        point(&mut data, at, to);
    }
    if workout.blocks.iter().any(|b| b.repeat > 1) {
        notes.push("Repeats are written out in full.".to_string());
    }
    if bands {
        notes.push("Bands are written as their midpoint, which ERG holds.".to_string());
    }
    if cadences {
        notes.push("Cadence targets are left out.".to_string());
    }
    if cues {
        notes.push("Cues are left out.".to_string());
    }
    let in_watts = |target| {
        matches!(
            target,
            Target::Steady(Power::Watts(_))
                | Target::Band(PowerRange::Watts(..))
                | Target::Ramp(PowerRange::Watts(..))
        )
    };
    if workout.steps().any(|s| in_watts(s.target)) {
        notes.push(format!(
            "Watts are written as % of an FTP of {ftp_watts} W."
        ));
    }

    let description = if workout.description.is_empty() {
        workout.name.clone()
    } else {
        workout.description.join(" ")
    };
    let text = format!(
        "[COURSE HEADER]\nVERSION = 2\nUNITS = ENGLISH\nDESCRIPTION = {}\nFILE NAME = {}\n\
         MINUTES PERCENT\n[END COURSE HEADER]\n[COURSE DATA]\n{data}[END COURSE DATA]\n",
        one_line(&description),
        one_line(&workout.name),
    );
    Ok((text, notes))
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "course_tests.rs"]
mod tests;
