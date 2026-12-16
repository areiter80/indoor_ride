//! The weekly planner: given a training-stress target and the minutes free each day,
//! pick library workouts for the week. Pure logic; the rider approves the result before
//! anything is put on a calendar.
//!
//! Each free day gets a share of the stress still to plan, in proportion to its minutes.
//! The day's pick is the workout that fits its minutes with the stress closest to that
//! share. No workout is picked twice in a week, and a hard workout the day after another
//! counts as further from the share than it is. The same inputs always give the same
//! week.

use chrono::{Datelike, Days, NaiveDate};

/// A library workout the planner may pick.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub name: String,
    pub seconds: u32,
    pub tss: f64,
    pub intensity_factor: f64,
}

/// One day of the week to plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub date: NaiveDate,
    /// Minutes free to ride; 0 is a rest day.
    pub minutes: u16,
    /// Something is already planned that day, so nothing is added.
    pub taken: bool,
}

impl Day {
    fn free(&self) -> bool {
        self.minutes > 0 && !self.taken
    }
}

/// The week: for each day, the index of the picked candidate, if any.
#[derive(Debug, Clone, PartialEq)]
pub struct Week {
    pub picks: Vec<Option<usize>>,
}

impl Week {
    /// The planned stress and seconds.
    pub fn totals(&self, candidates: &[Candidate]) -> (f64, u32) {
        self.picks
            .iter()
            .flatten()
            .filter_map(|&i| candidates.get(i))
            .fold((0.0, 0), |(tss, seconds), c| {
                (tss + c.tss, seconds + c.seconds)
            })
    }
}

/// How much further from the day's share a hard workout the day after another counts,
/// as a fraction of the share.
const BACK_TO_BACK_PENALTY: f64 = 0.5;

/// Plan the week. `hard_intensity` is the intensity factor (e.g. 0.85) at which a
/// workout counts as hard.
pub fn plan_week(
    candidates: &[Candidate],
    days: &[Day],
    weekly_tss: f64,
    hard_intensity: f64,
) -> Week {
    let mut picks: Vec<Option<usize>> = vec![None; days.len()];
    let mut used = vec![false; candidates.len()];
    let mut stress_left = weekly_tss.max(0.0);
    let mut minutes_left: u32 = days
        .iter()
        .filter(|d| d.free())
        .map(|d| u32::from(d.minutes))
        .sum();
    let is_hard = |i: usize| candidates[i].intensity_factor >= hard_intensity;

    for (index, day) in days.iter().enumerate() {
        if !day.free() {
            continue;
        }
        let share = if minutes_left == 0 {
            0.0
        } else {
            stress_left * f64::from(day.minutes) / f64::from(minutes_left)
        };
        minutes_left -= u32::from(day.minutes);
        let after_hard = index > 0
            && picks[index - 1].is_some_and(is_hard)
            && day.date.pred_opt() == Some(days[index - 1].date);
        let limit = u32::from(day.minutes) * 60;
        let best = candidates
            .iter()
            .enumerate()
            .filter(|(i, c)| !used[*i] && c.seconds > 0 && c.seconds <= limit)
            .map(|(i, c)| {
                let mut distance = (c.tss - share).abs();
                if after_hard && is_hard(i) {
                    distance += share * BACK_TO_BACK_PENALTY;
                }
                (i, distance)
            })
            // Closest first; then the longer, then by name, so the result never depends on
            // the library's order.
            .min_by(|(a, da), (b, db)| {
                da.total_cmp(db)
                    .then(candidates[*b].seconds.cmp(&candidates[*a].seconds))
                    .then(candidates[*a].name.cmp(&candidates[*b].name))
            });
        if let Some((i, _)) = best {
            used[i] = true;
            picks[index] = Some(i);
            stress_left = (stress_left - candidates[i].tss).max(0.0);
        }
    }
    Week { picks }
}

/// The Monday of the week holding `day`.
pub fn monday_of(day: NaiveDate) -> NaiveDate {
    day.checked_sub_days(Days::new(u64::from(day.weekday().num_days_from_monday())))
        .unwrap_or(day)
}

/// The seven days from `monday`.
pub fn week_dates(monday: NaiveDate) -> [NaiveDate; 7] {
    std::array::from_fn(|i| {
        monday
            .checked_add_days(Days::new(i as u64))
            .unwrap_or(monday)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workout(name: &str, minutes: u32, tss: f64, intensity: f64) -> Candidate {
        Candidate {
            name: name.to_string(),
            seconds: minutes * 60,
            tss,
            intensity_factor: intensity,
        }
    }

    fn library() -> Vec<Candidate> {
        vec![
            workout("Endurance 60", 60, 45.0, 0.67),
            workout("Endurance 90", 90, 68.0, 0.67),
            workout("Sweet spot 3x10", 60, 70.0, 0.84),
            workout("Threshold 2x20", 75, 90.0, 0.93),
            workout("VO2 5x4", 60, 75.0, 0.88),
            workout("Long endurance", 150, 120.0, 0.69),
        ]
    }

    fn week(minutes: [u16; 7]) -> Vec<Day> {
        let monday = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        week_dates(monday)
            .iter()
            .zip(minutes)
            .map(|(&date, minutes)| Day {
                date,
                minutes,
                taken: false,
            })
            .collect()
    }

    fn names(week: &Week, candidates: &[Candidate]) -> Vec<Option<String>> {
        week.picks
            .iter()
            .map(|p| p.map(|i| candidates[i].name.clone()))
            .collect()
    }

    #[test]
    fn the_week_comes_close_to_the_target_within_the_free_minutes() {
        let candidates = library();
        let days = week([0, 60, 60, 0, 60, 90, 150]);
        let planned = plan_week(&candidates, &days, 380.0, 0.85);

        assert_eq!(planned.picks[0], None);
        assert_eq!(planned.picks[3], None);
        for (day, pick) in days.iter().zip(&planned.picks) {
            if let Some(i) = pick {
                assert!(candidates[*i].seconds <= u32::from(day.minutes) * 60);
            }
        }
        let (tss, _) = planned.totals(&candidates);
        assert!((tss - 380.0).abs() <= 40.0, "{tss}");
        // No workout twice.
        let mut picked: Vec<usize> = planned.picks.iter().flatten().copied().collect();
        picked.sort_unstable();
        picked.dedup();
        assert_eq!(picked.len(), 5);
        // Always the same week.
        assert_eq!(plan_week(&candidates, &days, 380.0, 0.85), planned);
    }

    #[test]
    fn hard_days_are_not_back_to_back_when_something_else_fits() {
        let candidates = vec![
            workout("VO2 5x4", 60, 75.0, 0.88),
            workout("Threshold 3x12", 60, 72.0, 0.92),
            workout("Tempo 60", 60, 60.0, 0.80),
        ];
        let days = week([60, 60, 0, 0, 0, 0, 0]);
        let planned = plan_week(&candidates, &days, 150.0, 0.85);
        assert_eq!(
            names(&planned, &candidates)[..2],
            [Some("VO2 5x4".to_string()), Some("Tempo 60".to_string())]
        );
    }

    #[test]
    fn taken_days_and_days_nothing_fits_are_left_empty() {
        let candidates = vec![workout("Endurance 90", 90, 68.0, 0.67)];
        let mut days = week([90, 30, 90, 0, 0, 0, 0]);
        days[0].taken = true;
        let planned = plan_week(&candidates, &days, 200.0, 0.85);
        assert_eq!(
            planned.picks,
            vec![None, None, Some(0), None, None, None, None]
        );
    }

    #[test]
    fn weeks_start_on_monday() {
        let thursday = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        let monday = monday_of(thursday);
        assert_eq!(monday, NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
        assert_eq!(monday_of(monday), monday);
        assert_eq!(
            week_dates(monday)[6],
            NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
        );
    }
}
