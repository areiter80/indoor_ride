//! Heart-rate rides: ERG watts move slowly so the rider's heart rate settles on a target.
//!
//! Once every `adjust_seconds` of riding with a heart rate, the average over those
//! seconds is compared with the target. Within the deadband nothing changes; below it the
//! watts go up by at most `step_watts`, above it they come down by at most twice that, so
//! the ride backs off faster than it pushes. The watts stay between the limits, which the
//! settings keep at or below the steady max.
//!
//! It fails safe, never high: without a heart rate for `no_heart_rate_seconds`, the watts
//! drop back to the start (if they were above it) and stay until the heart rate is back.
//!
//! Pure: the controller calls `second` once a riding second, while ERG holds these watts.

/// The limits of a heart-rate ride, in watts and seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeartRateRules {
    pub start_watts: u16,
    pub min_watts: u16,
    pub max_watts: u16,
    pub adjust_seconds: u32,
    pub step_watts: u16,
    pub deadband_bpm: u8,
    pub no_heart_rate_seconds: u32,
}

/// The heart rates a target may be set to.
pub const TARGET_BPM: std::ops::RangeInclusive<u8> = 60..=220;

/// What a second of riding changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeartRateEvent {
    /// The watts went up to this.
    Raised(u16),
    /// The watts came down to this.
    Lowered(u16),
    /// No heart rate for too long: holding these watts until it's back.
    Lost(u16),
    /// The heart rate is back; adjusting again.
    Back,
}

/// The watts a heart-rate ride holds, and what it has seen of the heart rate.
#[derive(Debug, Clone, PartialEq)]
pub struct HeartRateHold {
    rules: HeartRateRules,
    target_bpm: u8,
    watts: u16,
    /// Heart rates since the last change.
    sum: u32,
    count: u32,
    /// Seconds in a row without a heart rate.
    missing: u32,
    lost: bool,
}

impl HeartRateHold {
    pub fn new(rules: HeartRateRules, target_bpm: u8) -> Self {
        let rules = HeartRateRules {
            max_watts: rules.max_watts.max(rules.min_watts),
            ..rules
        };
        Self {
            rules,
            target_bpm: target_bpm.clamp(*TARGET_BPM.start(), *TARGET_BPM.end()),
            watts: rules.start_watts.clamp(rules.min_watts, rules.max_watts),
            sum: 0,
            count: 0,
            missing: 0,
            lost: false,
        }
    }

    pub fn target_bpm(&self) -> u8 {
        self.target_bpm
    }

    pub fn watts(&self) -> u16 {
        self.watts
    }

    /// No heart rate has come for `no_heart_rate_seconds`.
    pub fn lost(&self) -> bool {
        self.lost
    }

    /// Move the target by `by` bpm, within [`TARGET_BPM`]. The seconds so far count
    /// towards the next change, against the new target.
    pub fn change_target(&mut self, by: i16) {
        let wanted = i16::from(self.target_bpm) + by;
        let wanted = wanted.clamp(i16::from(*TARGET_BPM.start()), i16::from(*TARGET_BPM.end()));
        self.target_bpm = u8::try_from(wanted).unwrap_or(self.target_bpm);
    }

    /// Count afresh, e.g. after a pause or a spell out of ERG: the heart rate then says
    /// little about these watts.
    pub fn restart(&mut self) {
        self.sum = 0;
        self.count = 0;
    }

    /// One riding second with this heart rate (None if there's no fresh reading).
    pub fn second(&mut self, heart_rate: Option<u8>) -> Option<HeartRateEvent> {
        let Some(bpm) = heart_rate.filter(|bpm| *bpm > 0) else {
            self.missing += 1;
            if !self.lost && self.missing >= self.rules.no_heart_rate_seconds {
                self.lost = true;
                self.restart();
                self.watts = self
                    .watts
                    .min(self.rules.start_watts.max(self.rules.min_watts));
                return Some(HeartRateEvent::Lost(self.watts));
            }
            return None;
        };
        self.missing = 0;
        if self.lost {
            self.lost = false;
            self.restart();
            return Some(HeartRateEvent::Back);
        }
        self.sum += u32::from(bpm);
        self.count += 1;
        if self.count < self.rules.adjust_seconds {
            return None;
        }
        let average = f64::from(self.sum) / f64::from(self.count);
        self.restart();
        let error = f64::from(self.target_bpm) - average;
        if error.abs() <= f64::from(self.rules.deadband_bpm) {
            return None;
        }
        // Rounded to whole watts, at least 1 W once outside the deadband.
        let by = error.abs().round().max(1.0);
        if error > 0.0 {
            let up = by.min(f64::from(self.rules.step_watts)) as u16;
            let watts = self.watts.saturating_add(up).min(self.rules.max_watts);
            (watts != self.watts).then(|| {
                self.watts = watts;
                HeartRateEvent::Raised(watts)
            })
        } else {
            let down = by.min(f64::from(self.rules.step_watts) * 2.0) as u16;
            let watts = self.watts.saturating_sub(down).max(self.rules.min_watts);
            (watts != self.watts).then(|| {
                self.watts = watts;
                HeartRateEvent::Lowered(watts)
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> HeartRateRules {
        HeartRateRules {
            start_watts: 100,
            min_watts: 70,
            max_watts: 175,
            adjust_seconds: 20,
            step_watts: 5,
            deadband_bpm: 2,
            no_heart_rate_seconds: 10,
        }
    }

    /// `seconds` riding seconds at `bpm`; the events they gave.
    fn ride(hold: &mut HeartRateHold, seconds: u32, bpm: Option<u8>) -> Vec<HeartRateEvent> {
        (0..seconds).filter_map(|_| hold.second(bpm)).collect()
    }

    #[test]
    fn it_starts_at_the_start_watts_within_the_limits() {
        assert_eq!(HeartRateHold::new(rules(), 130).watts(), 100);
        let low = HeartRateRules {
            start_watts: 50,
            ..rules()
        };
        assert_eq!(HeartRateHold::new(low, 130).watts(), 70);
        assert_eq!(HeartRateHold::new(rules(), 250).target_bpm(), 220);
    }

    #[test]
    fn below_the_target_it_raises_by_one_step_at_most_once_per_period() {
        let mut hold = HeartRateHold::new(rules(), 140);
        assert_eq!(ride(&mut hold, 19, Some(100)), vec![]);
        assert_eq!(hold.watts(), 100);
        assert_eq!(
            ride(&mut hold, 1, Some(100)),
            vec![HeartRateEvent::Raised(105)]
        );
        assert_eq!(
            ride(&mut hold, 40, Some(100)),
            vec![HeartRateEvent::Raised(110), HeartRateEvent::Raised(115)]
        );
    }

    #[test]
    fn a_small_error_moves_it_by_that_many_watts() {
        let mut hold = HeartRateHold::new(rules(), 140);
        assert_eq!(
            ride(&mut hold, 20, Some(137)),
            vec![HeartRateEvent::Raised(103)]
        );
    }

    #[test]
    fn above_the_target_it_comes_down_by_up_to_two_steps() {
        let mut hold = HeartRateHold::new(rules(), 120);
        assert_eq!(
            ride(&mut hold, 20, Some(150)),
            vec![HeartRateEvent::Lowered(90)]
        );
        assert_eq!(
            ride(&mut hold, 60, Some(150)),
            vec![HeartRateEvent::Lowered(80), HeartRateEvent::Lowered(70)]
        );
        // Not below the minimum.
        assert_eq!(ride(&mut hold, 20, Some(150)), vec![]);
        assert_eq!(hold.watts(), 70);
    }

    #[test]
    fn within_the_deadband_nothing_changes() {
        let mut hold = HeartRateHold::new(rules(), 140);
        assert_eq!(ride(&mut hold, 60, Some(138)), vec![]);
        assert_eq!(ride(&mut hold, 60, Some(142)), vec![]);
        assert_eq!(hold.watts(), 100);
    }

    #[test]
    fn it_never_goes_above_the_maximum() {
        let mut hold = HeartRateHold::new(rules(), 200);
        ride(&mut hold, 20 * 100, Some(100));
        assert_eq!(hold.watts(), 175);
    }

    #[test]
    fn the_average_over_the_period_counts_not_the_last_reading() {
        let mut hold = HeartRateHold::new(rules(), 140);
        ride(&mut hold, 10, Some(130));
        // 10 s at 130 and 10 s at 150 average 140: on target.
        assert_eq!(ride(&mut hold, 10, Some(150)), vec![]);
    }

    #[test]
    fn without_a_heart_rate_it_drops_to_the_start_and_waits() {
        let mut hold = HeartRateHold::new(rules(), 160);
        ride(&mut hold, 20 * 6, Some(120));
        assert_eq!(hold.watts(), 130);
        // A short gap changes nothing.
        assert_eq!(ride(&mut hold, 9, None), vec![]);
        assert_eq!(hold.watts(), 130);
        assert_eq!(ride(&mut hold, 1, None), vec![HeartRateEvent::Lost(100)]);
        assert!(hold.lost());
        assert_eq!(ride(&mut hold, 100, None), vec![]);
        assert_eq!(hold.watts(), 100);
        // Back: it counts afresh before the next change.
        assert_eq!(ride(&mut hold, 1, Some(120)), vec![HeartRateEvent::Back]);
        assert!(!hold.lost());
        assert_eq!(ride(&mut hold, 19, Some(120)), vec![]);
        assert_eq!(
            ride(&mut hold, 1, Some(120)),
            vec![HeartRateEvent::Raised(105)]
        );
    }

    #[test]
    fn lost_below_the_start_keeps_the_lower_watts() {
        let mut hold = HeartRateHold::new(rules(), 100);
        ride(&mut hold, 20, Some(150));
        assert_eq!(hold.watts(), 90);
        assert_eq!(ride(&mut hold, 10, None), vec![HeartRateEvent::Lost(90)]);
    }

    #[test]
    fn the_target_moves_within_its_range() {
        let mut hold = HeartRateHold::new(rules(), 130);
        hold.change_target(5);
        assert_eq!(hold.target_bpm(), 135);
        hold.change_target(-100);
        assert_eq!(hold.target_bpm(), 60);
        hold.change_target(500);
        assert_eq!(hold.target_bpm(), 220);
    }

    #[test]
    fn restart_counts_afresh() {
        let mut hold = HeartRateHold::new(rules(), 140);
        ride(&mut hold, 15, Some(100));
        hold.restart();
        assert_eq!(ride(&mut hold, 15, Some(100)), vec![]);
        assert_eq!(
            ride(&mut hold, 5, Some(100)),
            vec![HeartRateEvent::Raised(105)]
        );
    }
}
