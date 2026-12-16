//! What the rider chose to ride, and what a ride takes from the settings.

use crate::storage::settings::{GearSettings, Settings};
use crate::trainer::PowerLimits;
use crate::workouts::limits::StepLimits;
use crate::workouts::types::{Power, Step, Target, Workout};

use super::controller::{GearRules, PedalRules, RideSettings, SpiralRules};
use super::heart_rate::HeartRateRules;

/// How long the single step of a fixed-power, gear or heart-rate ride lasts. The rider
/// ends it before then.
pub const FIXED_POWER_SECONDS: u32 = 4 * 60 * 60;

/// What to ride.
#[derive(Debug, Clone)]
pub enum RideChoice {
    /// A workout from the data folder, in ERG.
    Workout(Workout),
    /// Hold this many watts in ERG until the rider ends the ride.
    FixedPower(u16),
    /// Ride in virtual gears on a road whose grade the rider sets.
    Gears,
    /// ERG watts that move slowly to hold this heart rate, in bpm.
    HeartRate(u8),
    /// No ERG: the trainer isn't controlled, the ride is only recorded.
    Free,
}

impl RideChoice {
    /// The ride's title, also used in its file name.
    pub fn title(&self) -> String {
        match self {
            RideChoice::Workout(workout) => workout.name.clone(),
            RideChoice::FixedPower(watts) => format!("ERG {watts} W"),
            RideChoice::Gears => String::from("Gear ride"),
            RideChoice::HeartRate(bpm) => format!("Heart rate {bpm} bpm"),
            RideChoice::Free => String::from("Free ride"),
        }
    }

    /// The workout the engine runs, if any. Fixed-power, gear and heart-rate rides are
    /// one long step: in ERG, a free ride (gears), or ERG from the heart-rate ride's start
    /// watts, which the ride then moves.
    pub fn workout(&self, settings: &Settings) -> Option<Workout> {
        let one_step = |target| {
            Some(Workout::from_steps(
                self.title(),
                vec![Step::seconds(FIXED_POWER_SECONDS, target)],
            ))
        };
        match self {
            RideChoice::Workout(workout) => Some(workout.clone()),
            RideChoice::FixedPower(watts) => one_step(Target::Steady(Power::Watts(*watts))),
            RideChoice::Gears => one_step(Target::FreeRide),
            RideChoice::HeartRate(_) => one_step(Target::Steady(Power::Watts(
                heart_rate_rules(settings).start_watts,
            ))),
            RideChoice::Free => None,
        }
    }

    /// The heart rate a heart-rate ride holds.
    pub fn heart_rate_bpm(&self) -> Option<u8> {
        match self {
            RideChoice::HeartRate(bpm) => Some(*bpm),
            _ => None,
        }
    }

    /// Whether the ride controls the trainer.
    pub fn is_erg(&self) -> bool {
        !matches!(self, RideChoice::Free)
    }
}

/// The ride controller's settings.
pub fn ride_settings(settings: &Settings) -> RideSettings {
    let spiral = &settings.spiral;
    RideSettings {
        ftp_watts: settings.rider.ftp_watts,
        low_target_watts: settings.power_limits.low_target_watts,
        steady_max_watts: settings.steady_max_watts(),
        reconnect_ramp_seconds: settings.power_limits.reconnect_ramp_seconds,
        return_ramp_seconds: spiral.ramp_seconds,
        spiral: SpiralRules {
            enabled: spiral.enabled,
            below_rpm: spiral.cadence_rpm,
            below_seconds: spiral.seconds,
            recover_rpm: spiral.recover_rpm,
            recover_seconds: spiral.recover_seconds,
            resistance_percent: spiral.resistance_percent,
        },
        pedaling: PedalRules {
            wait_to_start: settings.pedaling.wait_to_start,
            auto_pause: settings.pedaling.auto_pause,
            start_rpm: settings.pedaling.start_rpm,
            start_seconds: settings.pedaling.start_seconds,
            stop_seconds: settings.pedaling.stop_seconds,
        },
        gears: gear_rules(settings),
        heart_rate: heart_rate_rules(settings),
        interval_beeps: settings.sound.interval_beeps,
    }
}

/// The virtual gears from the settings.
pub fn gear_rules(settings: &Settings) -> GearRules {
    let gears = &settings.gears;
    // The settings were checked when read, so their drivetrain is a bike.
    let drivetrain = gears
        .drivetrain()
        .or_else(|_| GearSettings::default().drivetrain())
        .expect("the default gears make a bike");
    GearRules {
        drivetrain,
        start_gear: usize::from(gears.start_gear),
        mass_kg: f64::from(settings.rider.weight_kg) + f64::from(gears.bike_weight_kg),
        rolling_resistance: gears.rolling_resistance,
        air_drag_kg_per_m: gears.air_drag_kg_per_m,
        grade_step_percent: gears.grade_step_percent,
        max_grade_percent: gears.max_grade_percent,
        max_change_watts_per_second: f64::from(gears.max_change_watts_per_second),
    }
}

/// A heart-rate ride's limits from the settings, in watts; never above the steady max.
pub fn heart_rate_rules(settings: &Settings) -> HeartRateRules {
    let hr = &settings.heart_rate_mode;
    let steady_max = settings.steady_max_watts();
    let watts = |percent| settings.percent_ftp_watts(percent).min(steady_max);
    HeartRateRules {
        start_watts: watts(hr.start_percent_ftp),
        min_watts: watts(hr.min_percent_ftp),
        max_watts: watts(hr.max_percent_ftp),
        adjust_seconds: hr.adjust_seconds,
        step_watts: hr.step_watts,
        deadband_bpm: hr.deadband_bpm,
        no_heart_rate_seconds: hr.no_heart_rate_seconds,
    }
}

/// The limits a workout's steps are checked against before it can be ridden.
pub fn step_limits(settings: &Settings) -> StepLimits {
    StepLimits {
        ftp_watts: settings.rider.ftp_watts,
        steady_max_watts: settings.steady_max_watts(),
        ceiling_watts: settings.power_limits.ceiling_watts,
        long_step_seconds: settings.power_limits.long_step_seconds,
    }
}

/// The command filter's limits.
pub fn power_limits(settings: &Settings) -> PowerLimits {
    PowerLimits {
        ceiling_watts: settings.power_limits.ceiling_watts,
        steady_max_watts: settings.steady_max_watts(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_power_is_one_long_erg_step_at_those_watts() {
        let choice = RideChoice::FixedPower(150);
        let workout = choice.workout(&Settings::default()).unwrap();
        assert_eq!(choice.title(), "ERG 150 W");
        assert_eq!(workout.name, "ERG 150 W");
        assert_eq!(workout.step_count(), 1);
        assert_eq!(workout.seconds(), FIXED_POWER_SECONDS);
        assert_eq!(
            workout.steps().next().unwrap().target,
            Target::Steady(Power::Watts(150))
        );
        assert!(choice.is_erg());
    }

    #[test]
    fn a_free_ride_has_no_workout_and_no_erg() {
        assert!(RideChoice::Free.workout(&Settings::default()).is_none());
        assert!(!RideChoice::Free.is_erg());
        assert_eq!(RideChoice::Free.title(), "Free ride");
    }

    #[test]
    fn a_gear_ride_is_one_long_free_ride_step() {
        let choice = RideChoice::Gears;
        let workout = choice.workout(&Settings::default()).unwrap();
        assert_eq!(choice.title(), "Gear ride");
        assert_eq!(workout.seconds(), FIXED_POWER_SECONDS);
        assert_eq!(workout.steps().next().unwrap().target, Target::FreeRide);
        assert!(choice.is_erg());
        assert_eq!(choice.heart_rate_bpm(), None);
    }

    #[test]
    fn a_heart_rate_ride_starts_at_its_start_watts() {
        let mut settings = Settings::default();
        settings.rider.ftp_watts = 180;
        let choice = RideChoice::HeartRate(135);
        assert_eq!(choice.title(), "Heart rate 135 bpm");
        assert_eq!(choice.heart_rate_bpm(), Some(135));
        let workout = choice.workout(&settings).unwrap();
        // 55% of 180 W.
        assert_eq!(
            workout.steps().next().unwrap().target,
            Target::Steady(Power::Watts(99))
        );
        let rules = heart_rate_rules(&settings);
        assert_eq!((rules.min_watts, rules.max_watts), (72, 180));
        // Never above the steady max.
        settings.power_limits.steady_max_percent_ftp = 100;
        settings.heart_rate_mode.max_percent_ftp = 100;
        settings.rider.ftp_watts = 600;
        assert_eq!(heart_rate_rules(&settings).max_watts, 600);
    }

    #[test]
    fn the_gears_weigh_the_rider_and_the_bike() {
        let mut settings = Settings::default();
        settings.rider.weight_kg = 70.0;
        settings.gears.bike_weight_kg = 9.0;
        let rules = gear_rules(&settings);
        assert_eq!(rules.mass_kg, 79.0);
        assert_eq!(rules.start_gear, 10);
        assert_eq!(rules.drivetrain.gear_count(), 22);
    }

    #[test]
    fn limits_and_ride_settings_come_from_the_settings() {
        let mut settings = Settings::default();
        settings.rider.ftp_watts = 250;
        settings.power_limits.ceiling_watts = 700;
        settings.power_limits.steady_max_percent_ftp = 120;
        settings.power_limits.low_target_watts = 60;

        assert_eq!(
            power_limits(&settings),
            PowerLimits {
                ceiling_watts: 700,
                steady_max_watts: 300,
            }
        );
        let ride = ride_settings(&settings);
        assert_eq!(ride.ftp_watts, 250);
        assert_eq!(ride.low_target_watts, 60);
        settings.power_limits.long_step_seconds = 30;
        assert_eq!(
            step_limits(&settings),
            StepLimits {
                ftp_watts: 250,
                steady_max_watts: 300,
                ceiling_watts: 700,
                long_step_seconds: 30,
            }
        );
    }
}
