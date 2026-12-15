//! The ride debrief: a few sentences from Claude on how a workout ride went against its
//! plan. The ride is written out step by step, planned against ridden, from the samples
//! split at each step's lap; only those numbers are sent.

use super::api::{user_turn, AiError, Effort, Request};
use super::client::Claude;
use crate::recording::fit_summary::RideSummary;
use crate::recording::types::RideSample;
use crate::workouts::shorthand::step_text;
use crate::workouts::types::{Length, Step, Workout};

const MAX_TOKENS: u32 = 4_000;

const SYSTEM: &str = "You are a cycling coach. You get one indoor trainer ride: the planned \
workout step by step, and what the rider did in each step. Write a debrief of two or three \
sentences in plain text, with no greeting, headings, lists or markdown. Say how the ride went \
against the plan: steps completed, cut short or not reached; power against target, above all \
in the hard steps; heart rate or cadence when they tell something. Use only the numbers given \
and invent none. Be direct and specific; encouraging, without flattery. No medical advice.";

/// A finished workout ride, as the debrief needs it.
pub struct RideToDebrief<'a> {
    pub workout: &'a Workout,
    pub samples: &'a [RideSample],
    /// The riding second of each step's last sample (see `FinishedRide::lap_ends`).
    pub lap_ends: &'a [u32],
    pub ftp_watts: u16,
    /// The saved ride's numbers, if it was saved.
    pub summary: Option<&'a RideSummary>,
}

/// Ask Claude for the debrief of a ride written out by [`ride_report`].
pub async fn debrief(claude: &Claude, report: &str) -> Result<String, AiError> {
    let request = Request {
        max_tokens: MAX_TOKENS,
        system: SYSTEM.to_string(),
        messages: vec![user_turn(report)],
        effort: Effort::Low,
        schema: None,
    };
    Ok(claude.send(&request).await?.text.trim().to_string())
}

/// The ride, planned against ridden, as text.
pub fn ride_report(ride: &RideToDebrief<'_>) -> String {
    let workout = ride.workout;
    let mut text = format!("Workout: {}.", workout.name);
    if !workout.description.is_empty() {
        text.push_str(&format!(" {}", workout.description.join(" ")));
    }
    text.push_str(&format!(" The rider's FTP is {} W.\n\n", ride.ftp_watts));
    text.push_str(&totals(ride));
    text.push_str("\n\nSteps, planned and as ridden:\n");

    let parts = split_at_laps(ride.samples, ride.lap_ends);
    let steps = labelled_steps(workout);
    let finished = ride.lap_ends.len() >= steps.len();
    for (index, (label, step)) in steps.iter().enumerate() {
        text.push_str(&format!(
            "{}. {label}: {}",
            index + 1,
            plan_text(step, ride.ftp_watts)
        ));
        let ridden = parts.get(index).filter(|part| !part.is_empty());
        match ridden {
            Some(part) if index < ride.lap_ends.len() => {
                let mut length = clock(part.len() as u32);
                if let Length::Seconds(planned) = step.length {
                    if part.len() as u32 + 5 < planned {
                        length.push_str(&format!(" of {} (skipped early)", clock(planned)));
                    }
                }
                text.push_str(&format!(" Rode {length}; {}.", figures(part)));
            }
            Some(part) => text.push_str(&format!(
                " Rode {} before the ride ended; {}.",
                clock(part.len() as u32),
                figures(part)
            )),
            None => text.push_str(" Not ridden: the ride ended before it."),
        }
        text.push('\n');
    }
    if finished {
        if let Some(after) = parts.get(steps.len()).filter(|part| !part.is_empty()) {
            text.push_str(&format!(
                "After the workout: rode {}; {}.\n",
                clock(after.len() as u32),
                figures(after)
            ));
        }
    }
    text
}

/// Each step in riding order, labelled with its block and repeat.
fn labelled_steps(workout: &Workout) -> Vec<(String, &Step)> {
    let mut steps = Vec::new();
    for block in &workout.blocks {
        let name = block.name.clone().unwrap_or_else(|| "Block".to_string());
        for round in 1..=block.repeat {
            let label = if block.repeat > 1 {
                format!("{name}, round {round} of {}", block.repeat)
            } else {
                name.clone()
            };
            steps.extend(block.steps.iter().map(|step| (label.clone(), step)));
        }
    }
    steps
}

/// The samples of each step, then any after the last lap.
fn split_at_laps<'a>(samples: &'a [RideSample], lap_ends: &[u32]) -> Vec<&'a [RideSample]> {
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

fn plan_text(step: &Step, ftp: u16) -> String {
    let mut text = step_text(step);
    match step.target.watts_at(ftp, 0.5) {
        Some(watts) => text.push_str(&format!(" (about {watts:.0} W)")),
        None => text.push_str(" (no ERG target)"),
    }
    match step.length {
        Length::Seconds(_) => text.push('.'),
        Length::Lap => text.push_str(", until the rider skips it."),
    }
    text
}

/// A part's averages: `target averaged 228 W, power 226 W, heart rate 152 bpm, cadence
/// 91 rpm`.
fn figures(part: &[RideSample]) -> String {
    let mut figures = Vec::new();
    if let Some(target) = average(part.iter().map(|s| s.target_power)) {
        figures.push(format!("target averaged {target:.0} W"));
    }
    match average(part.iter().map(|s| s.power_watts)) {
        Some(power) => figures.push(format!("power {power:.0} W")),
        None => figures.push("no power reading".to_string()),
    }
    if let Some(hr) = average(part.iter().map(|s| s.heart_rate_bpm)) {
        figures.push(format!("heart rate {hr:.0} bpm"));
    }
    if let Some(cadence) = average(part.iter().map(|s| s.cadence_rpm)) {
        figures.push(format!("cadence {cadence:.0} rpm"));
    }
    figures.join(", ")
}

/// The ride's totals.
fn totals(ride: &RideToDebrief<'_>) -> String {
    let samples = ride.samples;
    let mut figures = vec![format!("Riding time {}", clock(samples.len() as u32))];
    if let Some(power) = average(samples.iter().map(|s| s.power_watts)) {
        figures.push(format!("average power {power:.0} W"));
    }
    if let Some(summary) = ride.summary {
        if let Some(np) = summary.normalized_power {
            figures.push(format!("normalized power {np} W"));
        }
        if let (Some(tss), Some(factor)) = (summary.tss(), summary.intensity_factor()) {
            figures.push(format!("TSS {tss:.0}, IF {factor:.2}"));
        }
    }
    if let Some(hr) = average(samples.iter().map(|s| s.heart_rate_bpm)) {
        let max = samples
            .iter()
            .filter_map(|s| s.heart_rate_bpm)
            .max()
            .unwrap_or(0);
        figures.push(format!("heart rate average {hr:.0} bpm, max {max}"));
    }
    format!("{}.", figures.join("; "))
}

/// The average of the readings there are.
fn average<T: Into<f64>>(values: impl Iterator<Item = Option<T>>) -> Option<f64> {
    let (sum, count) = values
        .flatten()
        .fold((0.0, 0u32), |(sum, count), v| (sum + v.into(), count + 1));
    (count > 0).then(|| sum / f64::from(count))
}

/// `4:05` or `1:02:05`.
fn clock(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ai::client::fake::*;
    use crate::secrets::{MemorySecrets, SecretName};
    use crate::workouts::shorthand::read_shorthand;

    /// `seconds` samples from `from`, each with these readings.
    fn ridden(from: u32, seconds: u32, target: u16, power: u16, hr: u8) -> Vec<RideSample> {
        (from..from + seconds)
            .map(|second| {
                let mut sample = RideSample::new(second);
                sample.target_power = Some(target);
                sample.power_watts = Some(power);
                sample.heart_rate_bpm = Some(hr);
                sample.cadence_rpm = Some(90);
                sample
            })
            .collect()
    }

    fn workout() -> Workout {
        read_shorthand(
            "# Two hard efforts.\nWarmup\n- 2m 50%\n\nMain Set 2x\n- 3m 100%\n- 1m 50%\n\nCooldown\n- 2m ramp 60-40%",
            "VO2 test",
        )
        .unwrap()
    }

    #[test]
    fn a_finished_ride_is_written_out_step_by_step() {
        let workout = workout();
        let mut samples = ridden(0, 120, 100, 102, 110);
        samples.extend(ridden(120, 180, 200, 205, 150));
        samples.extend(ridden(300, 60, 100, 98, 130));
        samples.extend(ridden(360, 100, 200, 180, 165)); // skipped after 1:40
        samples.extend(ridden(460, 60, 100, 99, 140));
        samples.extend(ridden(520, 120, 100, 95, 120));
        samples.extend(ridden(640, 30, 0, 80, 110)); // after the workout
        let lap_ends = [119, 299, 359, 459, 519, 639];
        let report = ride_report(&RideToDebrief {
            workout: &workout,
            samples: &samples,
            lap_ends: &lap_ends,
            ftp_watts: 200,
            summary: None,
        });
        assert!(
            report.starts_with("Workout: VO2 test. Two hard efforts. The rider's FTP is 200 W."),
            "{report}"
        );
        assert!(
            report.contains("Riding time 11:10; average power "),
            "{report}"
        );
        assert!(
            report.contains(
                "2. Main Set, round 1 of 2: 3m 100% (about 200 W). Rode 3:00; target averaged \
                 200 W, power 205 W, heart rate 150 bpm, cadence 90 rpm.\n"
            ),
            "{report}"
        );
        assert!(
            report.contains("4. Main Set, round 2 of 2: 3m 100% (about 200 W). Rode 1:40 of 3:00 (skipped early); target"),
            "{report}"
        );
        assert!(
            report.contains("6. Cooldown: 2m ramp 60-40% (about 100 W). Rode 2:00;"),
            "{report}"
        );
        assert!(report.contains("After the workout: rode 0:30;"), "{report}");
    }

    #[test]
    fn a_ride_ended_early_says_where() {
        let workout = workout();
        let mut samples = ridden(0, 120, 100, 100, 110);
        samples.extend(ridden(120, 90, 200, 190, 160));
        let report = ride_report(&RideToDebrief {
            workout: &workout,
            samples: &samples,
            lap_ends: &[119],
            ftp_watts: 200,
            summary: None,
        });
        assert!(
            report.contains("1. Warmup: 2m 50% (about 100 W). Rode 2:00;"),
            "{report}"
        );
        assert!(
            report.contains(
                "2. Main Set, round 1 of 2: 3m 100% (about 200 W). Rode 1:30 before the ride \
                 ended; target averaged 200 W, power 190 W, heart rate 160 bpm, cadence 90 rpm.\n"
            ),
            "{report}"
        );
        assert!(
            report.contains("3. Main Set, round 1 of 2: 1m 50% (about 100 W). Not ridden: the ride ended before it.\n"),
            "{report}"
        );
        assert!(!report.contains("After the workout"), "{report}");
    }

    #[tokio::test]
    async fn the_debrief_is_plain_text_at_low_effort() {
        let transport = FakeTransport::answering(vec![text("  Strong ride.  ")]);
        let claude = Claude::new(
            transport.clone(),
            Arc::new(MemorySecrets::with(SecretName::ClaudeApiKey, "sk-ant-k")),
            "claude-haiku-5-5",
        );
        assert_eq!(
            debrief(&claude, "the report").await.unwrap(),
            "Strong ride."
        );
        let body = &transport.bodies()[0];
        assert_eq!(
            body["output_config"],
            serde_json::json!({ "effort": "low" })
        );
        assert!(body["system"].as_str().unwrap().contains("two or three"));
        assert_eq!(body["messages"][0]["content"][0]["text"], "the report");
    }
}
