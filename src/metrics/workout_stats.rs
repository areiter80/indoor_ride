//! What a workout asks for, worked out from its target profile at the rider's FTP:
//! normalized power (30-second rolling average), intensity factor, TSS, time in each zone,
//! and a tag for the kind of workout it is.
//!
//! The profile is the target ERG holds each second: a band at its midpoint, a ramp at the
//! middle of each second. Free-ride steps have no target and lap steps no length, so
//! neither counts towards NP, IF, TSS, zones or the tag; the screens say so.

use crate::workouts::types::{Length, Workout};

/// Zone edges in % of FTP, from the settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneBounds {
    /// The top of zones 1 to 6; zone 7 is everything above.
    pub tops: [f64; 6],
    /// Sweet spot, from and to: between tempo and threshold.
    pub sweet_spot: (f64, f64),
}

/// Zones 1 to 7, by Coggan's names.
pub const ZONE_NAMES: [&str; 7] = [
    "Active Recovery",
    "Endurance",
    "Tempo",
    "Threshold",
    "VO2 Max",
    "Anaerobic",
    "Neuromuscular",
];

impl ZoneBounds {
    /// The zone (0 is zone 1) that `watts` falls in at `ftp_watts`: a zone's top belongs
    /// to it.
    pub fn zone_of(&self, watts: f64, ftp_watts: u16) -> usize {
        // Snapped to a millionth of a percent, so a step written at a zone's edge (55% of
        // an FTP of 213 is 117.15 W, which isn't exact in binary) stays in that zone.
        let percent = (watts * 100.0 / f64::from(ftp_watts.max(1)) * 1e6).round() / 1e6;
        self.tops
            .iter()
            .position(|&top| percent <= top)
            .unwrap_or(6)
    }

    /// Zone `zone`'s range (0 is zone 1), e.g. "55-75%"; the last is "150%+".
    pub fn range_text(&self, zone: usize) -> String {
        match zone {
            0 => format!("0-{}%", self.tops[0]),
            6 => format!("{}%+", self.tops[5]),
            _ => format!("{}-{}%", self.tops[zone - 1], self.tops[zone]),
        }
    }
}

/// The kind of workout, from where its work is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tag {
    Recovery,
    Endurance,
    Tempo,
    SweetSpot,
    Threshold,
    Vo2,
    Anaerobic,
}

impl Tag {
    pub const ALL: [Tag; 7] = [
        Tag::Recovery,
        Tag::Endurance,
        Tag::Tempo,
        Tag::SweetSpot,
        Tag::Threshold,
        Tag::Vo2,
        Tag::Anaerobic,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tag::Recovery => "Recovery",
            Tag::Endurance => "Endurance",
            Tag::Tempo => "Tempo",
            Tag::SweetSpot => "Sweet Spot",
            Tag::Threshold => "Threshold",
            Tag::Vo2 => "VO2",
            Tag::Anaerobic => "Anaerobic",
        }
    }

    /// The tag for a second at `percent` of FTP: zones 1 and 2 are recovery and
    /// endurance; zone 3 up to the sweet spot is tempo; above the sweet spot to the top of
    /// zone 4 is threshold; zone 5 is VO2; above it, anaerobic.
    fn of(percent: f64, zones: &ZoneBounds) -> Tag {
        let tops = zones.tops;
        let (sweet_low, sweet_high) = zones.sweet_spot;
        if percent <= tops[0] {
            Tag::Recovery
        } else if percent <= tops[1] {
            Tag::Endurance
        } else if percent < sweet_low {
            Tag::Tempo
        } else if percent <= sweet_high {
            Tag::SweetSpot
        } else if percent <= tops[3] {
            Tag::Threshold
        } else if percent <= tops[4] {
            Tag::Vo2
        } else {
            Tag::Anaerobic
        }
    }
}

/// When less of a workout's stress than this is above endurance, it's a recovery or
/// endurance workout, whatever short efforts it has.
const HARD_SHARE: f64 = 0.25;

/// The rolling average normalized power is built on.
const NP_WINDOW_SECONDS: usize = 30;

/// A workout's numbers at one FTP.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkoutStats {
    /// The fixed-length steps' time.
    pub seconds: u32,
    /// The part of it with a power target (free-ride steps have none).
    pub target_seconds: u32,
    /// It has a lap step, whose length is up to the rider.
    pub has_laps: bool,
    /// None when no second has a target.
    pub normalized_watts: Option<f64>,
    pub intensity_factor: Option<f64>,
    pub tss: f64,
    /// Seconds in zones 1 to 7.
    pub zone_seconds: [u32; 7],
    /// None when no second has a target.
    pub tag: Option<Tag>,
}

/// Works out `workout`'s numbers at `ftp_watts`.
pub fn workout_stats(workout: &Workout, ftp_watts: u16, zones: &ZoneBounds) -> WorkoutStats {
    let ftp = f64::from(ftp_watts.max(1));
    let mut seconds = 0u32;
    let mut has_laps = false;
    // The target each second that has one, in watts.
    let mut profile: Vec<f64> = Vec::new();
    for step in workout.steps() {
        let Length::Seconds(length) = step.length else {
            has_laps = true;
            continue;
        };
        seconds += length;
        for second in 0..length {
            let fraction = (f64::from(second) + 0.5) / f64::from(length);
            if let Some(watts) = step.target.watts_at(ftp_watts, fraction) {
                profile.push(watts);
            }
        }
    }

    let mut zone_seconds = [0u32; 7];
    let mut stress = [0.0f64; 7];
    for &watts in &profile {
        let percent = (watts * 100.0 / ftp * 1e6).round() / 1e6;
        zone_seconds[zones.zone_of(watts, ftp_watts)] += 1;
        stress[Tag::of(percent, zones) as usize] += (watts / ftp).powi(2);
    }

    let normalized_watts = normalized_power(&profile);
    let intensity_factor = normalized_watts.map(|np| np / ftp);
    let target_seconds = u32::try_from(profile.len()).unwrap_or(u32::MAX);
    let tss = intensity_factor.map_or(0.0, |factor| {
        f64::from(target_seconds) * factor * factor / 3600.0 * 100.0
    });
    WorkoutStats {
        seconds,
        target_seconds,
        has_laps,
        normalized_watts,
        intensity_factor,
        tss,
        zone_seconds,
        tag: tag(&stress, profile.is_empty()),
    }
}

/// The tag: the band with the most stress above endurance, unless that work is under
/// `HARD_SHARE` of the whole; then recovery or endurance, whichever has more.
fn tag(stress: &[f64; 7], nothing: bool) -> Option<Tag> {
    if nothing {
        return None;
    }
    let total: f64 = stress.iter().sum();
    let hard: f64 = stress[Tag::Tempo as usize..].iter().sum();
    let pick = |tags: &[Tag]| {
        // The later (harder) tag wins a tie.
        tags.iter()
            .copied()
            .max_by(|a, b| stress[*a as usize].total_cmp(&stress[*b as usize]))
    };
    if hard < HARD_SHARE * total {
        pick(&[Tag::Recovery, Tag::Endurance])
    } else {
        pick(&Tag::ALL[Tag::Tempo as usize..])
    }
}

/// The fourth root of the mean fourth power of the 30-second rolling average. A profile
/// shorter than the window is averaged whole.
fn normalized_power(profile: &[f64]) -> Option<f64> {
    if profile.is_empty() {
        return None;
    }
    if profile.len() < NP_WINDOW_SECONDS {
        let mean = profile.iter().sum::<f64>() / profile.len() as f64;
        return Some(mean);
    }
    let window = NP_WINDOW_SECONDS as f64;
    let mut sum: f64 = profile[..NP_WINDOW_SECONDS - 1].iter().sum();
    let mut fourth_powers = 0.0;
    for end in NP_WINDOW_SECONDS - 1..profile.len() {
        sum += profile[end];
        fourth_powers += (sum / window).powi(4);
        sum -= profile[end + 1 - NP_WINDOW_SECONDS];
    }
    let count = (profile.len() + 1 - NP_WINDOW_SECONDS) as f64;
    Some((fourth_powers / count).powf(0.25))
}

#[cfg(test)]
#[path = "workout_stats_tests.rs"]
mod tests;
