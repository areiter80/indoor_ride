//! `settings.toml` in the data folder: the rider's settings and the power limits.
//!
//! Every default is defined once, in the `Default` impls here. The file is written with
//! comments so it can be edited by hand. Unknown keys are an error, not ignored, so a typo
//! in a power limit can't silently fall back to the default.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::config::{Theme, Units, UserProfile};
use crate::metrics::workout_stats::ZoneBounds;

/// Everything in `settings.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub rider: RiderSettings,
    pub power_limits: PowerLimitSettings,
    pub zones: ZoneSettings,
    pub display: DisplaySettings,
}

/// The rider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RiderSettings {
    pub name: String,
    pub ftp_watts: u16,
    pub weight_kg: f32,
    pub max_hr: Option<u8>,
    pub resting_hr: Option<u8>,
}

/// Limits on the targets sent to the trainer (see "Power limits" in the brief).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PowerLimitSettings {
    /// Every target is clamped to this, whatever its source.
    pub ceiling_watts: u16,
    /// Targets the app makes up (intensity offsets, HR mode, the reconnect ramp) are
    /// capped at this share of FTP.
    pub steady_max_percent_ftp: u16,
    /// Sent on pause, end, exit and errors, and where the ramp starts after a reconnect.
    pub low_target_watts: u16,
    /// How long the ramp from the low target back to the workout's target takes after a
    /// reconnect.
    pub reconnect_ramp_seconds: u32,
    /// A workout step may stay above the steady max for at most this long; a longer one
    /// is an import error. Shorter ones are flagged.
    pub long_step_seconds: u32,
}

/// Power zones in % of FTP, for the library's time in zone and tags.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ZoneSettings {
    /// The top of zones 1 to 6; zone 7 is everything above the last.
    pub zone_tops_percent_ftp: [u16; 6],
    /// Sweet spot, from and to: between tempo and threshold.
    pub sweet_spot_percent_ftp: [u16; 2],
}

/// How the app looks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DisplaySettings {
    pub theme: Theme,
    pub units: Units,
}

impl Default for RiderSettings {
    fn default() -> Self {
        Self {
            name: "Cyclist".to_string(),
            ftp_watts: 200,
            weight_kg: 75.0,
            max_hr: None,
            resting_hr: None,
        }
    }
}

impl Default for PowerLimitSettings {
    fn default() -> Self {
        Self {
            ceiling_watts: 800,
            steady_max_percent_ftp: 150,
            low_target_watts: 50,
            reconnect_ramp_seconds: 10,
            long_step_seconds: 60,
        }
    }
}

impl Default for ZoneSettings {
    fn default() -> Self {
        // Coggan's seven zones, and the usual sweet spot.
        Self {
            zone_tops_percent_ftp: [55, 75, 90, 105, 120, 150],
            sweet_spot_percent_ftp: [88, 94],
        }
    }
}

impl ZoneSettings {
    /// The zone edges the library's numbers are worked out with.
    pub fn bounds(&self) -> ZoneBounds {
        let [low, high] = self.sweet_spot_percent_ftp;
        ZoneBounds {
            tops: self.zone_tops_percent_ftp.map(f64::from),
            sweet_spot: (f64::from(low), f64::from(high)),
        }
    }
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            units: Units::Metric,
        }
    }
}

/// Why `settings.toml` couldn't be used.
#[derive(Debug, Error, PartialEq)]
pub enum SettingsError {
    /// The file isn't valid TOML or has an unknown key or a wrong type.
    #[error("settings.toml can't be read: {0}")]
    Parse(String),
    /// A value is out of range.
    #[error("settings.toml has a value out of range: {0}")]
    Invalid(String),
}

impl Settings {
    /// Parse and check the contents of `settings.toml`. Missing keys take their defaults.
    pub fn from_toml(text: &str) -> Result<Self, SettingsError> {
        let settings: Settings =
            toml::from_str(text).map_err(|e| SettingsError::Parse(e.to_string()))?;
        settings.validate()?;
        Ok(settings)
    }

    /// Check that every value is in range.
    pub fn validate(&self) -> Result<(), SettingsError> {
        let invalid = |message: String| Err(SettingsError::Invalid(message));
        let rider = &self.rider;
        let limits = &self.power_limits;

        if !UserProfile::validate_ftp(rider.ftp_watts) {
            return invalid(format!(
                "rider.ftp_watts is {}; it must be between 50 and 600",
                rider.ftp_watts
            ));
        }
        if !UserProfile::validate_weight(rider.weight_kg) {
            return invalid(format!(
                "rider.weight_kg is {}; it must be between 30 and 200",
                rider.weight_kg
            ));
        }
        if !(100..=2000).contains(&limits.ceiling_watts) {
            return invalid(format!(
                "power_limits.ceiling_watts is {}; it must be between 100 and 2000",
                limits.ceiling_watts
            ));
        }
        if !(100..=300).contains(&limits.steady_max_percent_ftp) {
            return invalid(format!(
                "power_limits.steady_max_percent_ftp is {}; it must be between 100 and 300",
                limits.steady_max_percent_ftp
            ));
        }
        if limits.low_target_watts > limits.ceiling_watts.min(self.steady_max_watts()) {
            return invalid(format!(
                "power_limits.low_target_watts is {}; it must not be above the ceiling or the \
                 steady max ({} W)",
                limits.low_target_watts,
                limits.ceiling_watts.min(self.steady_max_watts())
            ));
        }
        if limits.reconnect_ramp_seconds > 120 {
            return invalid(format!(
                "power_limits.reconnect_ramp_seconds is {}; it must be at most 120",
                limits.reconnect_ramp_seconds
            ));
        }
        if limits.long_step_seconds > 600 {
            return invalid(format!(
                "power_limits.long_step_seconds is {}; it must be at most 600",
                limits.long_step_seconds
            ));
        }
        let tops = self.zones.zone_tops_percent_ftp;
        if tops[0] < 10 || tops[5] > 300 || tops.windows(2).any(|pair| pair[0] >= pair[1]) {
            return invalid(format!(
                "zones.zone_tops_percent_ftp is {tops:?}; each zone's top must be above the one \
                 before, from 10 to 300"
            ));
        }
        let [low, high] = self.zones.sweet_spot_percent_ftp;
        if !(low > tops[1] && low < high && high <= tops[3]) {
            return invalid(format!(
                "zones.sweet_spot_percent_ftp is [{low}, {high}]; it must go up, above zone 2's \
                 top ({}%) and no higher than zone 4's ({}%)",
                tops[1], tops[3]
            ));
        }
        Ok(())
    }

    /// The steady max in watts for the current FTP.
    pub fn steady_max_watts(&self) -> u16 {
        let watts = u32::from(self.rider.ftp_watts)
            * u32::from(self.power_limits.steady_max_percent_ftp)
            / 100;
        u16::try_from(watts).unwrap_or(u16::MAX)
    }

    /// The text written to `settings.toml`, with a comment on every key.
    pub fn to_toml(&self) -> String {
        let rider = &self.rider;
        let limits = &self.power_limits;
        let optional = |key: &str, value: Option<u8>| match value {
            Some(v) => format!("{key} = {v}\n"),
            None => format!("# {key} = \n"),
        };
        let mut text = String::new();
        text.push_str(
            "# Indoor Ride settings. Edit with the app closed, or in the app's Settings screen.\n\
             # A key left out takes its default; an unknown key is an error.\n\n",
        );
        text.push_str("[rider]\n");
        text.push_str(&format!("name = {}\n", toml_string(&rider.name)));
        text.push_str("# Functional threshold power, 50 to 600 W.\n");
        text.push_str(&format!("ftp_watts = {}\n", rider.ftp_watts));
        text.push_str(&format!("weight_kg = {:?}\n", rider.weight_kg));
        text.push_str("# Heart rates in bpm; remove the # to set one.\n");
        text.push_str(&optional("max_hr", rider.max_hr));
        text.push_str(&optional("resting_hr", rider.resting_hr));
        text.push_str("\n[power_limits]\n");
        text.push_str(
            "# Every target sent to the trainer is clamped to this, whatever its source.\n",
        );
        text.push_str(&format!("ceiling_watts = {}\n", limits.ceiling_watts));
        text.push_str(
            "# Targets the app makes up (intensity offsets, the ramp after a reconnect) are\n\
             # capped at this share of FTP.\n",
        );
        text.push_str(&format!(
            "steady_max_percent_ftp = {}\n",
            limits.steady_max_percent_ftp
        ));
        text.push_str(
            "# Sent when you pause or end a ride, when the app exits, and after an error.\n",
        );
        text.push_str(&format!("low_target_watts = {}\n", limits.low_target_watts));
        text.push_str("# Seconds to ramp back up to the workout's target after a reconnect.\n");
        text.push_str(&format!(
            "reconnect_ramp_seconds = {}\n",
            limits.reconnect_ramp_seconds
        ));
        text.push_str(
            "# A workout step may stay above the steady max for at most this many seconds;\n\
             # a longer one can't be ridden. Shorter ones are flagged before the ride.\n",
        );
        text.push_str(&format!(
            "long_step_seconds = {}\n",
            limits.long_step_seconds
        ));
        text.push_str("\n[zones]\n");
        text.push_str(
            "# The top of power zones 1 to 6 in % of FTP; zone 7 is everything above.\n\
             # Coggan's zones: recovery, endurance, tempo, threshold, VO2 max, anaerobic,\n\
             # neuromuscular.\n",
        );
        text.push_str(&format!(
            "zone_tops_percent_ftp = {:?}\n",
            self.zones.zone_tops_percent_ftp
        ));
        text.push_str(
            "# Sweet spot, from and to in % of FTP: tags workouts between tempo and threshold.\n",
        );
        text.push_str(&format!(
            "sweet_spot_percent_ftp = {:?}\n",
            self.zones.sweet_spot_percent_ftp
        ));
        text.push_str("\n[display]\n");
        text.push_str("# \"dark\" or \"light\"\n");
        text.push_str(&format!("theme = \"{}\"\n", theme_key(self.display.theme)));
        text.push_str("# \"metric\" or \"imperial\"\n");
        text.push_str(&format!("units = \"{}\"\n", units_key(self.display.units)));
        text
    }

    /// The rider profile the screens edit, built from these settings.
    pub fn profile(&self) -> UserProfile {
        let mut profile = UserProfile {
            id: uuid::Uuid::nil(),
            name: self.rider.name.clone(),
            weight_kg: self.rider.weight_kg,
            units: self.display.units,
            theme: self.display.theme,
            ..UserProfile::default()
        };
        // Both were validated, so these only recompute the zones.
        let _ = profile.set_ftp(self.rider.ftp_watts);
        profile.set_heart_rate(self.rider.max_hr, self.rider.resting_hr);
        profile
    }

    /// Copy what the Settings screen edits back from a profile.
    pub fn apply_profile(&mut self, profile: &UserProfile) {
        self.rider.name = profile.name.clone();
        self.rider.ftp_watts = profile.ftp;
        self.rider.weight_kg = profile.weight_kg;
        self.rider.max_hr = profile.max_hr;
        self.rider.resting_hr = profile.resting_hr;
        self.display.theme = profile.theme;
        self.display.units = profile.units;
    }
}

/// A TOML basic string, with quotes and backslashes escaped.
fn toml_string(value: &str) -> String {
    toml::Value::String(value.to_string()).to_string()
}

fn theme_key(theme: Theme) -> &'static str {
    match theme {
        Theme::Dark => "dark",
        Theme::Light => "light",
    }
}

fn units_key(units: Units) -> &'static str {
    match units {
        Units::Metric => "metric",
        Units::Imperial => "imperial",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_written_file_reads_back_the_same() {
        let mut settings = Settings::default();
        settings.rider.name = "Andy \"fast\" \\ rider".to_string();
        settings.rider.ftp_watts = 247;
        settings.rider.weight_kg = 71.5;
        settings.rider.max_hr = Some(186);
        settings.power_limits.ceiling_watts = 650;
        settings.zones.zone_tops_percent_ftp = [50, 70, 85, 100, 115, 140];
        settings.zones.sweet_spot_percent_ftp = [84, 97];
        settings.display.theme = Theme::Light;
        settings.display.units = Units::Imperial;

        let text = settings.to_toml();
        assert_eq!(Settings::from_toml(&text).unwrap(), settings);
        assert_eq!(
            Settings::from_toml(&Settings::default().to_toml()).unwrap(),
            Settings::default()
        );
        assert_eq!(
            settings.zones.bounds(),
            ZoneBounds {
                tops: [50.0, 70.0, 85.0, 100.0, 115.0, 140.0],
                sweet_spot: (84.0, 97.0),
            }
        );
    }

    #[test]
    fn missing_keys_take_their_defaults() {
        let settings = Settings::from_toml("[rider]\nftp_watts = 280\n").unwrap();
        assert_eq!(settings.rider.ftp_watts, 280);
        assert_eq!(settings.power_limits, PowerLimitSettings::default());
        assert_eq!(Settings::from_toml("").unwrap(), Settings::default());
    }

    #[test]
    fn a_misspelt_key_is_an_error() {
        let err = Settings::from_toml("[power_limits]\nceilling_watts = 400\n").unwrap_err();
        assert!(matches!(err, SettingsError::Parse(_)), "{err}");
        assert!(err.to_string().contains("ceilling_watts"), "{err}");
    }

    #[test]
    fn out_of_range_values_are_errors() {
        for text in [
            "[rider]\nftp_watts = 20\n",
            "[rider]\nweight_kg = 5.0\n",
            "[power_limits]\nceiling_watts = 5000\n",
            "[power_limits]\nsteady_max_percent_ftp = 90\n",
            "[power_limits]\nlow_target_watts = 500\n",
            "[power_limits]\nreconnect_ramp_seconds = 600\n",
            "[power_limits]\nlong_step_seconds = 3600\n",
            "[zones]\nzone_tops_percent_ftp = [55, 75, 75, 105, 120, 150]\n",
            "[zones]\nzone_tops_percent_ftp = [5, 75, 90, 105, 120, 150]\n",
            "[zones]\nzone_tops_percent_ftp = [55, 75, 90, 105, 120, 350]\n",
            "[zones]\nsweet_spot_percent_ftp = [94, 88]\n",
            "[zones]\nsweet_spot_percent_ftp = [70, 90]\n",
            "[zones]\nsweet_spot_percent_ftp = [88, 110]\n",
        ] {
            let err = Settings::from_toml(text).unwrap_err();
            assert!(matches!(err, SettingsError::Invalid(_)), "{text}: {err}");
        }
    }

    #[test]
    fn a_wrong_type_is_an_error() {
        assert!(Settings::from_toml("[rider]\nftp_watts = \"high\"\n").is_err());
        assert!(
            Settings::from_toml("[zones]\nzone_tops_percent_ftp = [55, 75, 90]\n").is_err(),
            "six zone tops"
        );
    }

    #[test]
    fn steady_max_follows_ftp() {
        let mut settings = Settings::default();
        settings.rider.ftp_watts = 240;
        assert_eq!(settings.steady_max_watts(), 360);
    }

    #[test]
    fn profile_round_trip_keeps_what_the_screen_edits() {
        let mut settings = Settings::default();
        let mut profile = settings.profile();
        profile.name = "Andy".to_string();
        profile.set_ftp(260).unwrap();
        profile.weight_kg = 70.0;
        profile.set_heart_rate(Some(190), Some(48));
        profile.theme = Theme::Light;

        settings.apply_profile(&profile);
        assert_eq!(settings.rider.ftp_watts, 260);
        assert_eq!(settings.rider.max_hr, Some(190));
        assert_eq!(settings.display.theme, Theme::Light);
        assert_eq!(
            settings.profile().power_zones.z4_threshold.max_watts,
            profile.power_zones.z4_threshold.max_watts
        );
    }
}
