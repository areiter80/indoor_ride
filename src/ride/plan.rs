//! What the rider chose to ride, and what a ride takes from the settings.

use crate::storage::settings::Settings;
use crate::trainer::PowerLimits;
use crate::workouts::limits::StepLimits;
use crate::workouts::types::{Power, Step, Target, Workout};

use super::controller::{RideSettings, SpiralRules};

/// How long a fixed-power ride's single step lasts. The rider ends it before then.
pub const FIXED_POWER_SECONDS: u32 = 4 * 60 * 60;

/// What to ride.
#[derive(Debug, Clone)]
pub enum RideChoice {
    /// A workout from the data folder, in ERG.
    Workout(Workout),
    /// Hold this many watts in ERG until the rider ends the ride.
    FixedPower(u16),
    /// No ERG: the trainer isn't controlled, the ride is only recorded.
    Free,
}

impl RideChoice {
    /// The ride's title, also used in its file name.
    pub fn title(&self) -> String {
        match self {
            RideChoice::Workout(workout) => workout.name.clone(),
            RideChoice::FixedPower(watts) => format!("ERG {watts} W"),
            RideChoice::Free => String::from("Free ride"),
        }
    }

    /// The workout the engine runs, if any.
    pub fn workout(&self) -> Option<Workout> {
        match self {
            RideChoice::Workout(workout) => Some(workout.clone()),
            RideChoice::FixedPower(watts) => Some(Workout::from_steps(
                self.title(),
                vec![Step::seconds(
                    FIXED_POWER_SECONDS,
                    Target::Steady(Power::Watts(*watts)),
                )],
            )),
            RideChoice::Free => None,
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
        resistance_start_percent: settings.resistance.start_percent,
        resistance_step_percent: settings.resistance.step_percent,
        interval_beeps: settings.sound.interval_beeps,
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
        let workout = choice.workout().unwrap();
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
        assert!(RideChoice::Free.workout().is_none());
        assert!(!RideChoice::Free.is_erg());
        assert_eq!(RideChoice::Free.title(), "Free ride");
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
