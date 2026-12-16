//! Virtual shifting: turn the road and the rider's cadence into a trainer power target for
//! the selected gear. Pure; the caller supplies time steps.
//!
//! Copied from OsmolControl's `crates/bike-gearing/src/shifting.rs` (see `mod.rs` for the
//! source, license and changes).

use super::{Drivetrain, Gear};

const G: f64 = 9.80665;

/// A cadence reading above this counts as this, so one wild reading can't ask for a
/// sprint's power.
pub const MAX_CADENCE_RPM: f64 = 150.0;

/// The road being ridden, in SI units (the terms of FTMS's indoor bike simulation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Road {
    pub grade_percent: f64,
    /// Rolling resistance coefficient.
    pub crr: f64,
    /// Wind resistance coefficient in kg/m (= CdA·ρ, as in FTMS).
    pub cw: f64,
    pub wind_mps: f64,
}

impl Road {
    /// Power needed to hold `speed_mps` on this road with total mass `mass_kg`. Never
    /// negative: descending is free-wheeling, the trainer cannot push the rider.
    pub fn power_w(&self, speed_mps: f64, mass_kg: f64) -> f64 {
        let theta = (self.grade_percent / 100.0).atan();
        let gravity = mass_kg * G * theta.sin();
        let rolling = mass_kg * G * self.crr * theta.cos();
        let air = speed_mps + self.wind_mps;
        let aero = 0.5 * self.cw * air * air.abs();
        ((gravity + rolling + aero) * speed_mps).max(0.0)
    }
}

/// The selected gear on a road, and the power target it asks for.
#[derive(Debug, Clone)]
pub struct VirtualShifter {
    drivetrain: Drivetrain,
    gears: Vec<Gear>,
    /// 0-based index into `gears`.
    index: usize,
    mass_kg: f64,
    road: Road,
    /// Largest change of the power target per second, so cadence spikes ramp smoothly.
    /// Shifts are not limited: the new gear's power applies at once.
    max_change_w_per_s: f64,
    target_w: Option<f64>,
}

impl VirtualShifter {
    /// A shifter in `start_gear` (1 = easiest; past the hardest is the hardest).
    pub fn new(
        drivetrain: Drivetrain,
        mass_kg: f64,
        road: Road,
        start_gear: usize,
        max_change_w_per_s: f64,
    ) -> Self {
        let gears = drivetrain.gears();
        let index = start_gear.clamp(1, gears.len().max(1)) - 1;
        Self {
            drivetrain,
            gears,
            index,
            mass_kg,
            road,
            max_change_w_per_s,
            target_w: None,
        }
    }

    pub fn road(&self) -> Road {
        self.road
    }

    /// A new grade. The power follows within the change limit.
    pub fn set_grade(&mut self, grade_percent: f64) {
        self.road.grade_percent = grade_percent;
    }

    pub fn gear(&self) -> Gear {
        self.gears[self.index]
    }

    pub fn gear_count(&self) -> usize {
        self.gears.len()
    }

    /// `harder` moves to a higher ratio. Returns false at either end of the range.
    pub fn shift(&mut self, harder: bool) -> bool {
        let next = if harder {
            (self.index + 1).min(self.gears.len() - 1)
        } else {
            self.index.saturating_sub(1)
        };
        let moved = next != self.index;
        self.index = next;
        if moved {
            // Skip the change limit so the shift is felt immediately.
            self.target_w = None;
        }
        moved
    }

    /// Start the change limit from `from_w` (e.g. the power the trainer held before), or
    /// with None, let the next update go straight to the gear's power.
    pub fn restart(&mut self, from_w: Option<f64>) {
        self.target_w = from_w;
    }

    pub fn virtual_speed_kmh(&self, cadence_rpm: f64) -> f64 {
        self.drivetrain
            .speed_kmh(&self.gear(), cadence_rpm.clamp(0.0, MAX_CADENCE_RPM))
    }

    /// The power this gear needs at `cadence_rpm` on the road, before the change limit.
    pub fn wanted_w(&self, cadence_rpm: Option<f64>) -> f64 {
        let speed = self.virtual_speed_kmh(cadence_rpm.unwrap_or(0.0)) / 3.6;
        self.road.power_w(speed, self.mass_kg)
    }

    /// Next power target after `dt_s` seconds. Unknown cadence (`None`) or zero cadence
    /// aims for 0 W, i.e. the trainer's minimum.
    pub fn update(&mut self, cadence_rpm: Option<f64>, dt_s: f64) -> f64 {
        let wanted = self.wanted_w(cadence_rpm);
        let step = self.max_change_w_per_s * dt_s.max(0.0);
        let next = match self.target_w {
            Some(previous) => previous + (wanted - previous).clamp(-step, step),
            None => wanted,
        };
        self.target_w = Some(next);
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLEW: f64 = 250.0;

    fn flat() -> Road {
        Road {
            wind_mps: 0.0,
            grade_percent: 0.0,
            crr: 0.004,
            cw: 0.51,
        }
    }

    fn shifter() -> VirtualShifter {
        let d = Drivetrain::new(
            &[50, 34],
            &[11, 12, 13, 14, 15, 17, 19, 21, 23, 25, 28],
            2136,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        VirtualShifter::new(d, 84.0, flat(), 11, SLEW)
    }

    #[test]
    fn physics_is_plausible() {
        // 84 kg at 30 km/h on the flat with Crr 0.004 and CdA·ρ 0.51: about 175 W.
        let p = flat().power_w(30.0 / 3.6, 84.0);
        assert!((165.0..185.0).contains(&p), "{p}");
        let climb = Road {
            grade_percent: 6.0,
            ..flat()
        };
        assert!(climb.power_w(3.0, 84.0) > 150.0);
        let descent = Road {
            grade_percent: -8.0,
            ..flat()
        };
        assert_eq!(descent.power_w(5.0, 84.0), 0.0);
        let headwind = Road {
            wind_mps: 3.0,
            ..flat()
        };
        assert!(headwind.power_w(8.0, 84.0) > flat().power_w(8.0, 84.0));
    }

    #[test]
    fn harder_gear_needs_more_power_at_same_cadence() {
        let mut s = shifter();
        s.set_grade(3.0);
        let low = s.update(Some(85.0), 100.0);
        assert!(s.shift(true));
        assert!(s.shift(true));
        let high = s.update(Some(85.0), 100.0);
        assert!(high > low, "{high} <= {low}");
    }

    #[test]
    fn steeper_road_needs_more_power() {
        let mut s = shifter();
        let flat_w = s.wanted_w(Some(85.0));
        s.set_grade(4.0);
        assert!(s.wanted_w(Some(85.0)) > flat_w + 50.0);
        assert_eq!(s.road().grade_percent, 4.0);
    }

    #[test]
    fn the_change_is_limited_but_a_shift_is_not() {
        let mut s = shifter();
        let first = s.update(Some(60.0), 0.5);
        let jump = s.update(Some(120.0), 0.5);
        assert!(jump - first <= SLEW * 0.5 + 1e-9);
        // A shift jumps straight to the new gear's power.
        assert!(s.shift(true));
        let shifted = s.update(Some(120.0), 0.01);
        assert_eq!(shifted, s.wanted_w(Some(120.0)));
        // Stopping lets the target fall to 0 W, within the limit.
        let mut stopping = shifter();
        stopping.restart(Some(300.0));
        assert_eq!(stopping.update(None, 1.0), 300.0 - SLEW);
        assert_eq!(stopping.update(None, 100.0), 0.0);
    }

    #[test]
    fn restart_starts_the_limit_from_the_power_given() {
        let mut s = shifter();
        s.restart(Some(100.0));
        let next = s.update(Some(120.0), 0.1);
        assert!((next - (100.0 + SLEW * 0.1)).abs() < 1e-9, "{next}");
        s.restart(None);
        assert_eq!(s.update(Some(120.0), 0.1), s.wanted_w(Some(120.0)));
    }

    #[test]
    fn a_wild_cadence_counts_as_the_most_there_is() {
        let s = shifter();
        assert_eq!(s.wanted_w(Some(400.0)), s.wanted_w(Some(MAX_CADENCE_RPM)));
        assert_eq!(s.wanted_w(Some(-5.0)), 0.0);
    }

    #[test]
    fn shifting_stops_at_the_ends_and_the_start_gear_is_clamped() {
        let mut s = shifter();
        assert_eq!(s.gear().number, 11);
        while s.shift(false) {}
        assert_eq!(s.gear().number, 1);
        assert!(!s.shift(false));
        while s.shift(true) {}
        assert_eq!(s.gear().number, s.gear_count());
        assert_eq!((s.gear().chainring, s.gear().cog), (50, 11));
        let d = Drivetrain::new(&[50], &[11, 13], 2100).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            VirtualShifter::new(d.clone(), 80.0, flat(), 9, SLEW)
                .gear()
                .number,
            2
        );
        assert_eq!(
            VirtualShifter::new(d, 80.0, flat(), 0, SLEW).gear().number,
            1
        );
    }
}
