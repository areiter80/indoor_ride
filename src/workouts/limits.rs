//! Workout steps above the steady max (see "Power limits" in the brief): flagged in the
//! preview, and an error when they stay above it for longer than the settings allow.
//!
//! The command filter clamps every target to the absolute ceiling whatever this says;
//! steps above the ceiling are flagged here too, so the rider sees it before riding.

use crate::workouts::types::{Length, Target, Workout, WorkoutError};

/// The limits a workout is checked against, from the settings and the rider's FTP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepLimits {
    pub ftp_watts: u16,
    pub steady_max_watts: u16,
    pub ceiling_watts: u16,
    /// A step may stay above the steady max for at most this long.
    pub long_step_seconds: u32,
}

/// A step that goes above the steady max.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HighStep {
    /// Counted from 1, before repeats are expanded.
    pub step: usize,
    /// The most watts ERG holds in the step at the rider's FTP.
    pub peak_watts: u16,
    /// How long it stays above the steady max; None for a lap step (no end).
    pub seconds_above: Option<u32>,
    /// The ceiling clamps it.
    pub above_ceiling: bool,
}

/// The steps above the steady max, to flag. Errors on the first one that stays above it
/// longer than `long_step_seconds`.
pub fn check_limits(workout: &Workout, limits: StepLimits) -> Result<Vec<HighStep>, WorkoutError> {
    let max = f64::from(limits.steady_max_watts);
    let mut high = Vec::new();
    for (index, step) in workout.blocks.iter().flat_map(|b| &b.steps).enumerate() {
        let Some(peak) = step.target.peak_watts(limits.ftp_watts) else {
            continue;
        };
        // The steady max is whole watts, rounded down (150% of 175 W is 262 W), so a step
        // at exactly the steady max (262.5 W) would be above it by the fraction alone:
        // compare in whole watts too.
        if peak.floor() <= max {
            continue;
        }
        let seconds_above = match step.length {
            Length::Lap => None,
            Length::Seconds(seconds) => Some(seconds_above(step.target, seconds, limits)),
        };
        let number = index + 1;
        let peak_watts = peak.round().min(f64::from(u16::MAX)) as u16;
        if seconds_above.is_none_or(|s| s > limits.long_step_seconds) {
            let how_long = match seconds_above {
                None => "it has no end (lap)".to_string(),
                Some(s) => format!("it stays above it for {s} s"),
            };
            return Err(WorkoutError::new(
                Some(number),
                format!(
                    "it asks for {peak_watts} W, above the steady max of {} W, and {how_long}; \
                     steps may stay above it for at most {} s (power_limits.long_step_seconds)",
                    limits.steady_max_watts, limits.long_step_seconds
                ),
            ));
        }
        high.push(HighStep {
            step: number,
            peak_watts,
            seconds_above,
            above_ceiling: peak_watts > limits.ceiling_watts,
        });
    }
    Ok(high)
}

/// How many of a step's `seconds` are above the steady max.
fn seconds_above(target: Target, seconds: u32, limits: StepLimits) -> u32 {
    let max = f64::from(limits.steady_max_watts);
    let Target::Ramp(_) = target else {
        return seconds;
    };
    let (Some(start), Some(end)) = (
        target.watts_at(limits.ftp_watts, 0.0),
        target.watts_at(limits.ftp_watts, 1.0),
    ) else {
        return 0;
    };
    let (low, high) = (start.min(end), start.max(end));
    if low > max {
        return seconds;
    }
    let share = (high - max) / (high - low);
    (f64::from(seconds) * share).ceil() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workouts::types::{Power, PowerRange, Step};

    const LIMITS: StepLimits = StepLimits {
        ftp_watts: 200,
        steady_max_watts: 300,
        ceiling_watts: 800,
        long_step_seconds: 60,
    };

    fn pct(p: f64) -> Target {
        Target::Steady(Power::PercentFtp(p))
    }

    #[test]
    fn a_long_step_at_exactly_the_steady_max_is_not_above_it() {
        // 150% of 175 W is 262.5 W; the steady max is 262 W.
        let limits = StepLimits {
            ftp_watts: 175,
            steady_max_watts: 262,
            ceiling_watts: 800,
            long_step_seconds: 60,
        };
        let at_max = Workout::from_steps("W", vec![Step::seconds(120, pct(150.0))]);
        assert_eq!(check_limits(&at_max, limits).unwrap(), []);
        let above = Workout::from_steps("W", vec![Step::seconds(120, pct(151.0))]);
        assert!(check_limits(&above, limits)
            .unwrap_err()
            .to_string()
            .contains("it asks for 264 W, above the steady max of 262 W"));
    }

    #[test]
    fn short_steps_above_the_steady_max_are_flagged() {
        let workout = Workout::from_steps(
            "W",
            vec![
                Step::seconds(600, pct(95.0)),
                Step::seconds(30, pct(200.0)),
                Step::seconds(60, Target::Steady(Power::Watts(1000))),
                Step::lap(Target::FreeRide),
            ],
        );
        let high = check_limits(&workout, LIMITS).unwrap();
        assert_eq!(
            high,
            [
                HighStep {
                    step: 2,
                    peak_watts: 400,
                    seconds_above: Some(30),
                    above_ceiling: false,
                },
                HighStep {
                    step: 3,
                    peak_watts: 1000,
                    seconds_above: Some(60),
                    above_ceiling: true,
                },
            ]
        );
    }

    #[test]
    fn a_long_step_above_the_steady_max_is_an_error() {
        let workout = Workout::from_steps(
            "W",
            vec![Step::seconds(60, pct(90.0)), Step::seconds(61, pct(151.0))],
        );
        let error = check_limits(&workout, LIMITS).unwrap_err();
        assert_eq!(error.step, Some(2));
        assert!(error.message.contains("302 W"), "{error}");
        assert!(error.message.contains("61 s"), "{error}");

        let open = Workout::from_steps("W", vec![Step::lap(pct(160.0))]);
        assert!(check_limits(&open, LIMITS).is_err());
    }

    #[test]
    fn a_band_counts_at_its_midpoint() {
        let workout = Workout::from_steps(
            "W",
            vec![Step::seconds(
                600,
                Target::Band(PowerRange::PercentFtp(140.0, 160.0)),
            )],
        );
        assert_eq!(check_limits(&workout, LIMITS), Ok(vec![]));
    }

    #[test]
    fn a_ramp_counts_only_the_part_above_the_steady_max() {
        // 200 W to 400 W over 100 s: above 300 W for the last 50 s.
        let ramp = |seconds| {
            Workout::from_steps(
                "W",
                vec![Step::seconds(
                    seconds,
                    Target::Ramp(PowerRange::Watts(200, 400)),
                )],
            )
        };
        let high = check_limits(&ramp(100), LIMITS).unwrap();
        assert_eq!(high[0].seconds_above, Some(50));
        assert_eq!(high[0].peak_watts, 400);
        assert!(check_limits(&ramp(130), LIMITS).is_err());
    }
}
