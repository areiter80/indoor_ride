//! The workout builder's logic: what a draft of shorthand says as the rider types it, and
//! rescaling a draft without touching the lines that don't change.
//!
//! The draft is read the same way a library file is: the shorthand reader, then the power
//! limit check. Problems point at the line they're on, so the editor can mark it.

use crate::metrics::workout_stats::{workout_stats, WorkoutStats, ZoneBounds};
use crate::workouts::limits::{check_limits, HighStep, StepLimits};
use crate::workouts::rescale::{change_intensity, fit_to_seconds};
use crate::workouts::shorthand::{read_shorthand, rewrite_steps, step_lines};
use crate::workouts::types::{ReadError, Workout};

/// The name a draft is read under while it has none.
pub const UNNAMED: &str = "New workout";

/// Why a draft can't be used yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The line it's on, counted from 1, if it's about one line.
    pub line: Option<usize>,
    pub message: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(line) => write!(f, "Line {line}: {}", self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

/// A step above the steady max, and its line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HighLine {
    pub step: HighStep,
    pub line: Option<usize>,
}

/// What a draft says.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    /// The workout, or the first problem in the draft.
    pub workout: Result<Workout, Problem>,
    /// Steps above the steady max, to flag.
    pub high_steps: Vec<HighLine>,
    /// The workout's numbers at the rider's FTP.
    pub stats: Option<WorkoutStats>,
    /// The shorthand reads, even if the workout can't be ridden (a step too high for too
    /// long): fitting and intensity can still change it.
    pub reads: bool,
    /// The line of each step, before repeats are expanded (see `shorthand::step_lines`).
    pub step_lines: Vec<usize>,
}

impl Analysis {
    /// Whether the draft can be saved: it reads, and can be ridden.
    pub fn is_usable(&self) -> bool {
        self.workout.is_ok()
    }

    /// The line the problem is on, if any.
    pub fn problem_line(&self) -> Option<usize> {
        self.workout.as_ref().err().and_then(|p| p.line)
    }
}

/// Read `text` as the workout `name`, check it against `limits`, and work out its numbers
/// at `limits.ftp_watts` with `zones`.
pub fn analyse(text: &str, name: &str, limits: StepLimits, zones: &ZoneBounds) -> Analysis {
    if text.trim().is_empty() {
        return Analysis {
            workout: Err(Problem {
                line: None,
                message: "No steps yet. A step is a line like \"- 10m 60%\".".to_string(),
            }),
            high_steps: Vec::new(),
            stats: None,
            reads: false,
            step_lines: Vec::new(),
        };
    }
    let lines = step_lines(text);
    let line_of = |step: usize| step.checked_sub(1).and_then(|i| lines.get(i).copied());
    let workout = match read_shorthand(text, name_or_unnamed(name)) {
        Ok(workout) => workout,
        Err(error) => {
            let problem = match error {
                ReadError::Line { line, message } => Problem {
                    line: Some(line),
                    message,
                },
                other => Problem {
                    line: None,
                    message: other.to_string(),
                },
            };
            return Analysis {
                workout: Err(problem),
                high_steps: Vec::new(),
                stats: None,
                reads: false,
                step_lines: lines,
            };
        }
    };
    match check_limits(&workout, limits) {
        Ok(high) => {
            let stats = workout_stats(&workout, limits.ftp_watts, zones);
            Analysis {
                workout: Ok(workout),
                high_steps: high
                    .into_iter()
                    .map(|step| HighLine {
                        step,
                        line: line_of(step.step),
                    })
                    .collect(),
                stats: Some(stats),
                reads: true,
                step_lines: lines,
            }
        }
        Err(error) => Analysis {
            workout: Err(Problem {
                line: error.step.and_then(line_of),
                message: error.message,
            }),
            high_steps: Vec::new(),
            stats: None,
            reads: true,
            step_lines: lines,
        },
    }
}

fn name_or_unnamed(name: &str) -> &str {
    match name.trim() {
        "" => UNNAMED,
        name => name,
    }
}

/// `text` with its fixed-length steps fitted into `minutes` (see `rescale`), and a line
/// saying what changed. Flexible steps are those at or below the top of zone 2; open-ended
/// steps aren't counted.
pub fn fit_text(
    text: &str,
    minutes: u32,
    ftp_watts: u16,
    zones: &ZoneBounds,
) -> Result<(String, String), String> {
    let workout = read_shorthand(text, UNNAMED).map_err(|e| e.to_string())?;
    let seconds = minutes
        .checked_mul(60)
        .ok_or_else(|| "that's too long".to_string())?;
    let fitted = fit_to_seconds(&workout, seconds, ftp_watts, zones.tops[1])?;
    // Open-ended steps have no length to fit.
    let besides = if workout.has_laps() {
        " The open-ended step isn't counted."
    } else {
        ""
    };
    if fitted.workout == workout {
        return Ok((
            text.to_string(),
            format!("It's {minutes} minutes already.{besides}"),
        ));
    }
    let what = if (fitted.key_factor - 1.0).abs() <= f64::EPSILON {
        format!(
            "Fitted to {minutes} minutes: recoveries, warm-up, cool-down and endurance steps \
             ×{:.2}; key intervals unchanged.",
            fitted.flexible_factor
        )
    } else if (fitted.flexible_factor - 1.0).abs() <= f64::EPSILON {
        format!(
            "Fitted to {minutes} minutes: key intervals ×{:.2}.",
            fitted.key_factor
        )
    } else {
        format!(
            "Fitted to {minutes} minutes: recoveries, warm-up, cool-down and endurance steps \
             ×{:.2}, key intervals ×{:.2}.",
            fitted.flexible_factor, fitted.key_factor
        )
    };
    Ok((
        rewrite_steps(text, &workout, &fitted.workout),
        format!("{what}{besides}"),
    ))
}

/// `text` with every target `percent` harder (or easier), and a line saying so.
pub fn intensity_text(text: &str, percent: f64) -> Result<(String, String), String> {
    let workout = read_shorthand(text, UNNAMED).map_err(|e| e.to_string())?;
    let changed = change_intensity(&workout, percent)?;
    let what = if percent >= 0.0 {
        format!("Every target {percent}% harder.")
    } else {
        format!("Every target {}% easier.", -percent)
    };
    Ok((rewrite_steps(text, &workout, &changed), what))
}

#[cfg(test)]
#[path = "draft_tests.rs"]
mod tests;
