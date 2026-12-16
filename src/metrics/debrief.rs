//! The post-ride debrief without AI: each workout step planned against ridden, how close
//! the power came to the target, and how the heart rate drifted across a block's repeats.
//!
//! The samples are split at each step's lap (`FinishedRide::lap_ends`). Pure logic: no
//! clock, files or UI.

use crate::recording::types::RideSample;
use crate::workouts::shorthand::step_text;
use crate::workouts::types::{Length, Step, Workout};

/// A step ridden this many seconds short of its plan counts as skipped early.
const SKIP_SLACK_SECONDS: u32 = 5;

/// How a step went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Ridden to the end (or, for an open-ended step, until the rider skipped it).
    Done,
    /// The rider skipped it before its time was up.
    SkippedEarly,
    /// The ride ended during it.
    EndedDuring,
    /// The ride ended before it.
    NotRidden,
}

/// One workout step, planned against ridden.
#[derive(Debug, Clone, PartialEq)]
pub struct StepResult {
    /// 1 is the first step ridden.
    pub number: usize,
    /// The block's name, with the round when the block repeats.
    pub label: String,
    /// The step in shorthand, e.g. `3m 100%`.
    pub plan: String,
    /// None for an open-ended step.
    pub planned_seconds: Option<u32>,
    /// The planned power at the rider's FTP (a ramp's middle); None for a free ride.
    pub planned_watts: Option<f64>,
    pub ridden_seconds: u32,
    pub outcome: Outcome,
    /// Averages over the seconds ridden that had a reading.
    pub target_watts: Option<f64>,
    pub power_watts: Option<f64>,
    pub heart_rate_bpm: Option<f64>,
    pub cadence_rpm: Option<f64>,
    /// Power as a percentage of the target the trainer held (or, where it held none, as
    /// in gears, of the planned power). None for a free-ride step or without power.
    pub compliance_percent: Option<f64>,
}

/// One round of a repeated effort.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Round {
    /// 1 is the first.
    pub round: u32,
    pub power_watts: f64,
    /// Over the second half of the step, once the heart rate has caught up.
    pub heart_rate_bpm: f64,
}

/// How the heart rate moved across a block's repeated effort.
#[derive(Debug, Clone, PartialEq)]
pub struct Drift {
    /// The block's name.
    pub block: String,
    /// The effort, in shorthand: the block's hardest step.
    pub plan: String,
    /// The rounds ridden with power and heart rate, in order.
    pub rounds: Vec<Round>,
    /// Heart rate, last round against the first.
    pub change_bpm: f64,
    /// Heart rate per watt, last round against the first: how much harder the same
    /// work was on the heart.
    pub change_percent: f64,
}

/// A workout ride, planned against ridden.
#[derive(Debug, Clone, PartialEq)]
pub struct RideDebrief {
    pub steps: Vec<StepResult>,
    /// Ridden after the workout ended, if anything.
    pub after_seconds: u32,
    /// One for each repeated block ridden at least twice with heart rate.
    pub drifts: Vec<Drift>,
}

impl RideDebrief {
    /// Steps ridden to the end, of all.
    pub fn done(&self) -> (usize, usize) {
        let done = self
            .steps
            .iter()
            .filter(|s| s.outcome == Outcome::Done)
            .count();
        (done, self.steps.len())
    }
}

/// Each step in riding order, labelled with its block and round.
pub fn labelled_steps(workout: &Workout) -> Vec<(String, &Step)> {
    riding_order(workout)
        .into_iter()
        .map(|s| (s.label, s.step))
        .collect()
}

struct Placed<'a> {
    label: String,
    step: &'a Step,
    block: usize,
    round: u32,
    index_in_block: usize,
}

fn riding_order(workout: &Workout) -> Vec<Placed<'_>> {
    let mut steps = Vec::new();
    for (block_index, block) in workout.blocks.iter().enumerate() {
        let name = block.name.clone().unwrap_or_else(|| "Block".to_string());
        for round in 1..=block.repeat {
            let label = if block.repeat > 1 {
                format!("{name}, round {round} of {}", block.repeat)
            } else {
                name.clone()
            };
            for (index_in_block, step) in block.steps.iter().enumerate() {
                steps.push(Placed {
                    label: label.clone(),
                    step,
                    block: block_index,
                    round,
                    index_in_block,
                });
            }
        }
    }
    steps
}

/// The samples of each step, then any after the last lap.
pub fn split_at_laps<'a>(samples: &'a [RideSample], lap_ends: &[u32]) -> Vec<&'a [RideSample]> {
    let mut parts = Vec::new();
    let mut start = 0;
    for &end in lap_ends {
        let stop = start + samples[start..].partition_point(|s| s.elapsed_seconds <= end);
        parts.push(&samples[start..stop]);
        start = stop;
    }
    parts.push(&samples[start..]);
    parts
}

/// The average of the readings there are.
pub fn average<T: Into<f64>>(values: impl Iterator<Item = Option<T>>) -> Option<f64> {
    let (sum, count) = values
        .flatten()
        .fold((0.0, 0u32), |(sum, count), v| (sum + v.into(), count + 1));
    (count > 0).then(|| sum / f64::from(count))
}

/// The power ridden, as `(riding second, % of FTP)`: the average of the `window`
/// seconds up to each one, skipping seconds without a reading. The seconds count the
/// samples, as the steps' ridden lengths do.
pub fn power_line(samples: &[RideSample], ftp_watts: u16, window: usize) -> Vec<(f64, f64)> {
    let ftp = f64::from(ftp_watts.max(1));
    let window = window.max(1);
    (0..samples.len())
        .filter_map(|i| {
            let from = (i + 1).saturating_sub(window);
            average(samples[from..=i].iter().map(|s| s.power_watts))
                .map(|watts| (i as f64, watts * 100.0 / ftp))
        })
        .collect()
}

/// The debrief of a workout ride.
pub fn debrief(
    workout: &Workout,
    samples: &[RideSample],
    lap_ends: &[u32],
    ftp_watts: u16,
) -> RideDebrief {
    let parts = split_at_laps(samples, lap_ends);
    let order = riding_order(workout);
    let mut steps = Vec::new();
    for (index, placed) in order.iter().enumerate() {
        let part = parts.get(index).copied().unwrap_or(&[]);
        let lapped = index < lap_ends.len();
        let planned_seconds = match placed.step.length {
            Length::Seconds(seconds) => Some(seconds),
            Length::Lap => None,
        };
        let ridden_seconds = part.len() as u32;
        let outcome = if part.is_empty() && !lapped {
            Outcome::NotRidden
        } else if !lapped {
            Outcome::EndedDuring
        } else if planned_seconds.is_some_and(|p| ridden_seconds + SKIP_SLACK_SECONDS < p) {
            Outcome::SkippedEarly
        } else {
            Outcome::Done
        };
        let planned_watts = placed.step.target.watts_at(ftp_watts, 0.5);
        let target_watts = average(part.iter().map(|s| s.target_power));
        let power_watts = average(part.iter().map(|s| s.power_watts));
        let compliance_percent = match (power_watts, target_watts.or(planned_watts)) {
            (Some(power), Some(target)) if planned_watts.is_some() && target > 0.0 => {
                Some(power / target * 100.0)
            }
            _ => None,
        };
        steps.push(StepResult {
            number: index + 1,
            label: placed.label.clone(),
            plan: step_text(placed.step),
            planned_seconds,
            planned_watts,
            ridden_seconds,
            outcome,
            target_watts,
            power_watts,
            heart_rate_bpm: average(part.iter().map(|s| s.heart_rate_bpm)),
            cadence_rpm: average(part.iter().map(|s| s.cadence_rpm)),
            compliance_percent,
        });
    }
    let after_seconds = if lap_ends.len() >= order.len() {
        parts.get(order.len()).map_or(0, |p| p.len() as u32)
    } else {
        0
    };
    RideDebrief {
        drifts: drifts(workout, &order, &parts, ftp_watts),
        steps,
        after_seconds,
    }
}

/// Heart-rate drift across each repeated block's hardest step.
fn drifts(
    workout: &Workout,
    order: &[Placed<'_>],
    parts: &[&[RideSample]],
    ftp_watts: u16,
) -> Vec<Drift> {
    let mut drifts = Vec::new();
    for (block_index, block) in workout.blocks.iter().enumerate() {
        if block.repeat < 2 {
            continue;
        }
        // The effort: the step with the highest planned power.
        let Some((effort, step)) = block
            .steps
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.target.watts_at(ftp_watts, 0.5).map(|w| (i, s, w)))
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(i, s, _)| (i, s))
        else {
            continue;
        };
        let mut rounds = Vec::new();
        for (index, placed) in order.iter().enumerate() {
            if placed.block != block_index || placed.index_in_block != effort {
                continue;
            }
            let Some(part) = parts.get(index).filter(|p| p.len() >= 2) else {
                continue;
            };
            let second_half = &part[part.len() / 2..];
            let (Some(power), Some(heart_rate)) = (
                average(part.iter().map(|s| s.power_watts)),
                average(second_half.iter().map(|s| s.heart_rate_bpm)),
            ) else {
                continue;
            };
            if power <= 0.0 {
                continue;
            }
            rounds.push(Round {
                round: placed.round,
                power_watts: power,
                heart_rate_bpm: heart_rate,
            });
        }
        let (Some(first), Some(last)) = (rounds.first().copied(), rounds.last().copied()) else {
            continue;
        };
        if rounds.len() < 2 {
            continue;
        }
        let per_watt = |r: Round| r.heart_rate_bpm / r.power_watts;
        drifts.push(Drift {
            block: block.name.clone().unwrap_or_else(|| "Block".to_string()),
            plan: step_text(step),
            change_bpm: last.heart_rate_bpm - first.heart_rate_bpm,
            change_percent: (per_watt(last) / per_watt(first) - 1.0) * 100.0,
            rounds,
        });
    }
    drifts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workouts::shorthand::read_shorthand;

    /// `seconds` samples from `from`, each with these readings.
    fn ridden(from: u32, seconds: u32, target: Option<u16>, power: u16, hr: u8) -> Vec<RideSample> {
        (from..from + seconds)
            .map(|second| {
                let mut sample = RideSample::new(second);
                sample.target_power = target;
                sample.power_watts = Some(power);
                sample.heart_rate_bpm = Some(hr);
                sample.cadence_rpm = Some(90);
                sample
            })
            .collect()
    }

    fn workout() -> Workout {
        read_shorthand(
            "Warmup\n- 2m 50%\n\nMain Set 3x\n- 3m 100%\n- 1m 50%\n\nCooldown\n- 2m freeride",
            "VO2 test",
        )
        .unwrap()
    }

    #[test]
    fn each_step_is_planned_against_ridden_with_its_compliance() {
        let mut samples = ridden(0, 120, Some(100), 102, 110);
        samples.extend(ridden(120, 180, Some(200), 190, 150));
        samples.extend(ridden(300, 60, Some(100), 100, 130));
        samples.extend(ridden(360, 100, Some(200), 200, 160)); // skipped at 1:40
        samples.extend(ridden(460, 60, None, 120, 140)); // in gears: no target recorded
        samples.extend(ridden(520, 180, Some(200), 200, 165));
        samples.extend(ridden(700, 60, Some(100), 100, 140));
        samples.extend(ridden(760, 120, None, 90, 120));
        samples.extend(ridden(880, 30, Some(50), 50, 110));
        let lap_ends = [119, 299, 359, 459, 519, 699, 759, 879];
        let result = debrief(&workout(), &samples, &lap_ends, 200);

        assert_eq!(result.steps.len(), 8);
        assert_eq!(result.done(), (7, 8));
        let effort = &result.steps[1];
        assert_eq!(effort.label, "Main Set, round 1 of 3");
        assert_eq!(effort.plan, "3m 100%");
        assert_eq!(effort.planned_seconds, Some(180));
        assert_eq!(effort.planned_watts, Some(200.0));
        assert_eq!(effort.ridden_seconds, 180);
        assert_eq!(effort.outcome, Outcome::Done);
        assert_eq!(effort.compliance_percent, Some(95.0));
        assert_eq!(result.steps[3].outcome, Outcome::SkippedEarly);
        // No target recorded: against the planned 100 W.
        assert_eq!(result.steps[4].compliance_percent, Some(120.0));
        let free = &result.steps[7];
        assert_eq!(free.planned_watts, None);
        assert_eq!(free.compliance_percent, None);
        assert_eq!(free.power_watts, Some(90.0));
        assert_eq!(result.after_seconds, 30);
    }

    #[test]
    fn the_heart_rate_drift_compares_the_repeats_hardest_step() {
        let mut samples = ridden(0, 120, Some(100), 100, 110);
        // Round 1: 150 bpm at 200 W; round 2: 160 bpm at 200 W; round 3: 165 at 210 W.
        samples.extend(ridden(120, 180, Some(200), 200, 150));
        samples.extend(ridden(300, 60, Some(100), 100, 130));
        samples.extend(ridden(360, 180, Some(200), 200, 160));
        samples.extend(ridden(540, 60, Some(100), 100, 135));
        samples.extend(ridden(600, 180, Some(200), 210, 165));
        let lap_ends = [119, 299, 359, 539, 599];
        let result = debrief(&workout(), &samples, &lap_ends, 200);
        assert_eq!(result.steps[5].outcome, Outcome::EndedDuring);
        assert_eq!(result.steps[6].outcome, Outcome::NotRidden);
        assert_eq!(result.steps[6].ridden_seconds, 0);

        assert_eq!(result.drifts.len(), 1);
        let drift = &result.drifts[0];
        assert_eq!(drift.block, "Main Set");
        assert_eq!(drift.plan, "3m 100%");
        assert_eq!(
            drift.rounds.iter().map(|r| r.round).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(drift.change_bpm, 15.0);
        // 165/210 against 150/200.
        let expected = (165.0 / 210.0) / (150.0 / 200.0) * 100.0 - 100.0;
        assert!((drift.change_percent - expected).abs() < 1e-9);
    }

    #[test]
    fn the_power_line_is_a_rolling_average_in_percent_of_ftp() {
        let mut samples = ridden(0, 3, None, 100, 100);
        samples.extend(ridden(3, 3, None, 300, 100));
        samples[1].power_watts = None;
        let line = power_line(&samples, 200, 3);
        assert_eq!(line[0], (0.0, 50.0));
        assert_eq!(line[1], (1.0, 50.0), "a second without power is skipped");
        assert_eq!(line[3], (3.0, (100.0 + 300.0) / 2.0 / 2.0));
        assert_eq!(line[5], (5.0, 150.0));
    }

    #[test]
    fn the_drift_uses_the_second_half_and_needs_two_rounds_with_heart_rate() {
        let mut first_effort = ridden(120, 90, Some(200), 200, 120);
        first_effort.extend(ridden(210, 90, Some(200), 200, 150));
        let mut samples = ridden(0, 120, Some(100), 100, 110);
        samples.extend(first_effort);
        samples.extend(ridden(300, 60, Some(100), 100, 130));
        let mut second = ridden(360, 180, Some(200), 200, 0);
        for s in &mut second {
            s.heart_rate_bpm = None;
        }
        samples.extend(second);
        let lap_ends = [119, 299, 359, 539];
        let result = debrief(&workout(), &samples, &lap_ends, 200);
        assert!(result.drifts.is_empty(), "one round with a heart rate");

        let mut samples = ridden(0, 120, Some(100), 100, 110);
        let mut effort = ridden(120, 90, Some(200), 200, 120);
        effort.extend(ridden(210, 90, Some(200), 200, 150));
        samples.extend(effort);
        samples.extend(ridden(300, 60, Some(100), 100, 130));
        samples.extend(ridden(360, 180, Some(200), 200, 156));
        let result = debrief(&workout(), &samples, &[119, 299, 359, 539], 200);
        assert_eq!(result.drifts[0].rounds[0].heart_rate_bpm, 150.0);
        assert_eq!(result.drifts[0].change_bpm, 6.0);
    }
}
