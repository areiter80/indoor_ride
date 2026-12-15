//! Rescaling a workout: fit it to a length, or make it harder or easier. Pure math on the
//! model; the builder writes the changed steps back into the shorthand text.
//!
//! Fitting changes the flexible steps first: recoveries, warm-ups, cool-downs and
//! endurance work (every step that peaks at or below the top of zone 2), and free-ride
//! steps. They stretch or shrink by up to [`FLEX_MIN`]–[`FLEX_MAX`] times. Only if that
//! isn't enough do the key intervals change too, within the same limits. Repeat counts
//! and lap steps stay as they are.

use crate::workouts::types::{Block, Length, Power, PowerRange, Step, Target, Workout};

/// Flexible steps change by at least this factor before key intervals change at all.
pub const FLEX_MIN: f64 = 0.5;
/// Flexible steps change by at most this factor before key intervals change at all.
pub const FLEX_MAX: f64 = 2.0;
/// Changed step lengths are rounded to this many seconds.
pub const ROUND_SECONDS: u32 = 5;
/// The shortest step fitting makes.
pub const MIN_STEP_SECONDS: u32 = 5;
/// The most intensity can change in one go, in percent either way.
pub const MAX_INTENSITY_CHANGE: f64 = 50.0;

/// A workout fitted to a new length.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitted {
    pub workout: Workout,
    /// The fixed-length steps' time now, with repeats.
    pub seconds: u32,
    /// How much the flexible steps and the key intervals were stretched (above 1) or
    /// shrunk (below 1).
    pub flexible_factor: f64,
    pub key_factor: f64,
}

/// Fit `workout`'s fixed-length steps into `seconds`, changing flexible steps first. A step
/// is flexible if it's a free ride or never asks for more than `flexible_top_percent` of
/// FTP at `ftp_watts` (the top of zone 2).
pub fn fit_to_seconds(
    workout: &Workout,
    seconds: u32,
    ftp_watts: u16,
    flexible_top_percent: f64,
) -> Result<Fitted, String> {
    let flexible = |step: &Step| is_flexible(step, ftp_watts, flexible_top_percent);
    let (mut flexible_total, mut key_total) = (0u64, 0u64);
    for block in &workout.blocks {
        for step in &block.steps {
            if let Length::Seconds(length) = step.length {
                let time = u64::from(length) * u64::from(block.repeat);
                if flexible(step) {
                    flexible_total += time;
                } else {
                    key_total += time;
                }
            }
        }
    }
    let total = flexible_total + key_total;
    if total == 0 {
        return Err("the workout has no fixed-length steps to fit".to_string());
    }
    if seconds == 0 {
        return Err("choose a length of at least a minute".to_string());
    }
    if u64::from(seconds) == total {
        return Ok(Fitted {
            workout: workout.clone(),
            seconds,
            flexible_factor: 1.0,
            key_factor: 1.0,
        });
    }

    let (wanted, flex, key) = (seconds as f64, flexible_total as f64, key_total as f64);
    let (flexible_factor, key_factor) = if key_total == 0 {
        (wanted / flex, 1.0)
    } else if flexible_total == 0 {
        (1.0, wanted / key)
    } else {
        let factor = (wanted - key) / flex;
        if (FLEX_MIN..=FLEX_MAX).contains(&factor) {
            (factor, 1.0)
        } else {
            let factor = factor.clamp(FLEX_MIN, FLEX_MAX);
            let key_factor = (wanted - flex * factor) / key;
            if !(FLEX_MIN..=FLEX_MAX).contains(&key_factor) {
                let shortest = (total as f64 * FLEX_MIN / 60.0).ceil();
                let longest = (total as f64 * FLEX_MAX / 60.0).floor();
                return Err(format!(
                    "{} would change the key intervals to {}; this workout fits into \
                     {shortest:.0} to {longest:.0} minutes",
                    minutes_text(seconds),
                    if key_factor < FLEX_MIN {
                        "less than half their length"
                    } else {
                        "more than twice their length"
                    }
                ));
            }
            (factor, key_factor)
        }
    };

    let mut fitted = workout.clone();
    for block in &mut fitted.blocks {
        for step in &mut block.steps {
            let Length::Seconds(length) = step.length else {
                continue;
            };
            let factor = if flexible(step) {
                flexible_factor
            } else {
                key_factor
            };
            step.length = Length::Seconds(scaled_seconds(length, factor));
        }
    }
    absorb_rounding(&mut fitted, seconds, |step| {
        let factor = if flexible(step) {
            flexible_factor
        } else {
            key_factor
        };
        (factor - 1.0).abs() > f64::EPSILON
    });
    let seconds = fitted.seconds();
    Ok(Fitted {
        workout: fitted,
        seconds,
        flexible_factor,
        key_factor,
    })
}

/// Whether fitting treats `step` as flexible.
pub fn is_flexible(step: &Step, ftp_watts: u16, flexible_top_percent: f64) -> bool {
    match step.target.peak_watts(ftp_watts) {
        None => true,
        Some(watts) => {
            // Snapped like the zones, so a step written at the top of zone 2 counts.
            let percent = (watts * 100.0 / f64::from(ftp_watts.max(1)) * 1e6).round() / 1e6;
            percent <= flexible_top_percent
        }
    }
}

/// `length` times `factor`, rounded to `ROUND_SECONDS`; unchanged for a factor of 1.
fn scaled_seconds(length: u32, factor: f64) -> u32 {
    if (factor - 1.0).abs() <= f64::EPSILON {
        return length;
    }
    let step = f64::from(ROUND_SECONDS);
    let rounded = (f64::from(length) * factor / step).round() * step;
    (rounded as u32).max(MIN_STEP_SECONDS)
}

/// Rounding leaves the total a few seconds off: put the difference on the longest step
/// that was changed and is ridden once, so the workout comes out at `seconds` exactly.
fn absorb_rounding(workout: &mut Workout, seconds: u32, changed: impl Fn(&Step) -> bool) {
    let difference = i64::from(seconds) - i64::from(workout.seconds());
    if difference == 0 {
        return;
    }
    let longest = workout
        .blocks
        .iter_mut()
        .filter(|block| block.repeat == 1)
        .flat_map(|block| block.steps.iter_mut())
        .filter(|step| changed(step))
        .filter_map(|step| match step.length {
            Length::Seconds(length) => Some((length, step)),
            Length::Lap => None,
        })
        .max_by_key(|(length, _)| *length);
    if let Some((length, step)) = longest {
        let adjusted = i64::from(length) + difference;
        if adjusted >= i64::from(MIN_STEP_SECONDS) {
            step.length = Length::Seconds(u32::try_from(adjusted).unwrap_or(length));
        }
    }
}

/// Make every target `percent` harder (or easier, if negative): shares of FTP to a tenth
/// of a percent, watts to the watt. Free-ride steps, lengths and cadence stay.
pub fn change_intensity(workout: &Workout, percent: f64) -> Result<Workout, String> {
    if !percent.is_finite() || percent.abs() > MAX_INTENSITY_CHANGE {
        return Err(format!(
            "intensity can change by up to {MAX_INTENSITY_CHANGE:.0}% at a time"
        ));
    }
    let factor = 1.0 + percent / 100.0;
    let share = |p: f64| (p * factor * 10.0).round() / 10.0;
    let watts = |w: u16| {
        let scaled = (f64::from(w) * factor).round();
        scaled.clamp(0.0, f64::from(u16::MAX)) as u16
    };
    let power = |power: Power| match power {
        Power::PercentFtp(p) => Power::PercentFtp(share(p)),
        Power::Watts(w) => Power::Watts(watts(w)),
    };
    let range = |range: PowerRange| match range {
        PowerRange::PercentFtp(a, b) => PowerRange::PercentFtp(share(a), share(b)),
        PowerRange::Watts(a, b) => PowerRange::Watts(watts(a), watts(b)),
    };
    let mut changed = workout.clone();
    for step in changed
        .blocks
        .iter_mut()
        .flat_map(|b: &mut Block| &mut b.steps)
    {
        step.target = match step.target {
            Target::Steady(p) => Target::Steady(power(p)),
            Target::Band(r) => Target::Band(range(r)),
            Target::Ramp(r) => Target::Ramp(range(r)),
            Target::FreeRide => Target::FreeRide,
        };
    }
    changed.check().map_err(|e| e.to_string())?;
    Ok(changed)
}

/// "45 minutes", "1 minute", or "90 seconds" for a length that isn't whole minutes.
fn minutes_text(seconds: u32) -> String {
    match (seconds / 60, seconds % 60) {
        (1, 0) => "1 minute".to_string(),
        (m, 0) => format!("{m} minutes"),
        _ => format!("{seconds} seconds"),
    }
}

#[cfg(test)]
#[path = "rescale_tests.rs"]
mod tests;
