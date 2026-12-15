//! `settings.toml` in the data folder: the rider's settings, the power limits, the zones,
//! ERG spiral protection, resistance mode, the ride's keys and sounds, whether the AI
//! features are on, and where rides are uploaded.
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
    pub spiral: SpiralSettings,
    pub resistance: ResistanceSettings,
    pub keys: KeySettings,
    pub sound: SoundSettings,
    pub display: DisplaySettings,
    pub ai: AiSettings,
    pub intervals: IntervalsSettings,
    pub strava: StravaSettings,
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

/// ERG spiral protection: when cadence drops too low in ERG, the trainer lets go
/// (resistance mode) until the rider spins back up, then ramps back to the target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpiralSettings {
    pub enabled: bool,
    /// Below this cadence...
    pub cadence_rpm: u8,
    /// ...for this many seconds, ERG lets go.
    pub seconds: u32,
    /// At or above this cadence...
    pub recover_rpm: u8,
    /// ...for this many seconds, ERG comes back.
    pub recover_seconds: u32,
    /// The resistance while ERG has let go, in % of the trainer's range.
    pub resistance_percent: u8,
    /// How long the ramp back to the ERG target takes, after spiral protection, a free-ride
    /// step or resistance mode.
    pub ramp_seconds: u32,
}

/// Resistance mode, for free-ride steps and when the rider switches out of ERG.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ResistanceSettings {
    /// Where a ride's resistance starts, in % of the trainer's range.
    pub start_percent: u8,
    /// How much one shift up or down changes it, in % of the range.
    pub step_percent: u8,
}

/// What the rider can do from the keyboard (or BikeControl) during a ride.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RideKey {
    PauseResume,
    SkipStep,
    IntensityUp1,
    IntensityDown1,
    IntensityUp5,
    IntensityDown5,
    ShiftUp,
    ShiftDown,
    SwitchMode,
    EndRide,
    DismissMessages,
}

impl RideKey {
    pub const ALL: [RideKey; 11] = [
        RideKey::PauseResume,
        RideKey::SkipStep,
        RideKey::IntensityUp1,
        RideKey::IntensityDown1,
        RideKey::IntensityUp5,
        RideKey::IntensityDown5,
        RideKey::ShiftUp,
        RideKey::ShiftDown,
        RideKey::SwitchMode,
        RideKey::EndRide,
        RideKey::DismissMessages,
    ];

    /// Its key in `settings.toml`.
    pub fn setting(self) -> &'static str {
        match self {
            RideKey::PauseResume => "pause_resume",
            RideKey::SkipStep => "skip_step",
            RideKey::IntensityUp1 => "intensity_up_1",
            RideKey::IntensityDown1 => "intensity_down_1",
            RideKey::IntensityUp5 => "intensity_up_5",
            RideKey::IntensityDown5 => "intensity_down_5",
            RideKey::ShiftUp => "shift_up",
            RideKey::ShiftDown => "shift_down",
            RideKey::SwitchMode => "switch_mode",
            RideKey::EndRide => "end_ride",
            RideKey::DismissMessages => "dismiss_messages",
        }
    }

    /// What it does, in words.
    pub fn label(self) -> &'static str {
        match self {
            RideKey::PauseResume => "Pause / resume",
            RideKey::SkipStep => "Skip step",
            RideKey::IntensityUp1 => "Intensity +1%",
            RideKey::IntensityDown1 => "Intensity -1%",
            RideKey::IntensityUp5 => "Intensity +5%",
            RideKey::IntensityDown5 => "Intensity -5%",
            RideKey::ShiftUp => "Shift up (harder, in resistance mode)",
            RideKey::ShiftDown => "Shift down (easier, in resistance mode)",
            RideKey::SwitchMode => "Switch ERG / resistance",
            RideKey::EndRide => "End ride (press twice)",
            RideKey::DismissMessages => "Dismiss messages",
        }
    }
}

/// The ride's keys, by name: `A` to `Z`, `0` to `9`, `F1` to `F20`, or one of
/// [`NAMED_KEYS`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KeySettings {
    pub pause_resume: String,
    pub skip_step: String,
    pub intensity_up_1: String,
    pub intensity_down_1: String,
    pub intensity_up_5: String,
    pub intensity_down_5: String,
    pub shift_up: String,
    pub shift_down: String,
    pub switch_mode: String,
    pub end_ride: String,
    pub dismiss_messages: String,
}

/// Key names besides letters, digits and F-keys.
pub const NAMED_KEYS: [&str; 26] = [
    "Space",
    "Enter",
    "Tab",
    "Backspace",
    "Escape",
    "Up",
    "Down",
    "Left",
    "Right",
    "PageUp",
    "PageDown",
    "Home",
    "End",
    "Insert",
    "Delete",
    "Minus",
    "Plus",
    "Equals",
    "Comma",
    "Period",
    "Slash",
    "Backslash",
    "Semicolon",
    "Quote",
    "OpenBracket",
    "CloseBracket",
];

/// Whether `name` is a key the ride can use.
pub fn is_key_name(name: &str) -> bool {
    let single = |range: std::ops::RangeInclusive<char>| {
        let mut chars = name.chars();
        matches!((chars.next(), chars.next()), (Some(c), None) if range.contains(&c))
    };
    let f_key = name
        .strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=20).contains(&n) && !name.starts_with("F0"));
    single('A'..='Z') || single('0'..='9') || f_key || NAMED_KEYS.contains(&name)
}

impl KeySettings {
    /// The key for `action`.
    pub fn key(&self, action: RideKey) -> &str {
        match action {
            RideKey::PauseResume => &self.pause_resume,
            RideKey::SkipStep => &self.skip_step,
            RideKey::IntensityUp1 => &self.intensity_up_1,
            RideKey::IntensityDown1 => &self.intensity_down_1,
            RideKey::IntensityUp5 => &self.intensity_up_5,
            RideKey::IntensityDown5 => &self.intensity_down_5,
            RideKey::ShiftUp => &self.shift_up,
            RideKey::ShiftDown => &self.shift_down,
            RideKey::SwitchMode => &self.switch_mode,
            RideKey::EndRide => &self.end_ride,
            RideKey::DismissMessages => &self.dismiss_messages,
        }
    }
}

/// Sounds during a ride.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SoundSettings {
    /// Beep 3, 2, 1 before each step of a workout, and on the change.
    pub interval_beeps: bool,
}

/// How the app looks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DisplaySettings {
    pub theme: Theme,
    pub units: Units,
}

/// The optional AI features. Off by default; while off, the app makes no request to
/// Anthropic. The API key is in the OS keychain, never here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AiSettings {
    pub enabled: bool,
    /// The Claude model the requests name.
    pub model: String,
}

/// intervals.icu: uploading each ride and showing today's planned workout. Off by default;
/// while off, the app makes no request to intervals.icu. The API key is in the OS keychain,
/// never here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IntervalsSettings {
    pub enabled: bool,
}

/// Strava: uploading each ride. Off by default; while off, the app makes no request to
/// Strava. The client secret and the connection's tokens are in the OS keychain, never
/// here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StravaSettings {
    pub enabled: bool,
    /// The Client ID of the rider's own Strava API application (not a secret); None until
    /// they make one.
    pub client_id: Option<u64>,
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

impl Default for SpiralSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            cadence_rpm: 60,
            seconds: 3,
            recover_rpm: 70,
            recover_seconds: 2,
            resistance_percent: 10,
            ramp_seconds: 10,
        }
    }
}

impl Default for ResistanceSettings {
    fn default() -> Self {
        Self {
            start_percent: 20,
            step_percent: 5,
        }
    }
}

impl Default for KeySettings {
    fn default() -> Self {
        let key = |name: &str| name.to_string();
        Self {
            pause_resume: key("Space"),
            skip_step: key("S"),
            intensity_up_1: key("Up"),
            intensity_down_1: key("Down"),
            intensity_up_5: key("PageUp"),
            intensity_down_5: key("PageDown"),
            shift_up: key("Right"),
            shift_down: key("Left"),
            switch_mode: key("M"),
            end_ride: key("E"),
            dismiss_messages: key("D"),
        }
    }
}

impl Default for SoundSettings {
    fn default() -> Self {
        Self {
            interval_beeps: true,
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

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            model: "claude-haiku-5-5".to_string(),
        }
    }
}

/// Why `settings.toml` couldn't be used.
#[derive(Debug, Error, PartialEq)]
pub enum SettingsError {
    /// The file isn't valid TOML or has an unknown key or a wrong type.
    #[error("settings.toml can't be read: {0}")]
    Parse(String),
    /// A value is out of range or clashes with another.
    #[error("settings.toml has a value that won't work: {0}")]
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
        self.validate_ride_controls()
    }

    /// The spiral protection, resistance mode and key settings.
    fn validate_ride_controls(&self) -> Result<(), SettingsError> {
        let invalid = |message: String| Err(SettingsError::Invalid(message));
        let spiral = &self.spiral;
        if !(30..=100).contains(&spiral.cadence_rpm) {
            return invalid(format!(
                "spiral.cadence_rpm is {}; it must be between 30 and 100",
                spiral.cadence_rpm
            ));
        }
        if !(spiral.cadence_rpm..=120).contains(&spiral.recover_rpm) {
            return invalid(format!(
                "spiral.recover_rpm is {}; it must be from spiral.cadence_rpm ({}) to 120",
                spiral.recover_rpm, spiral.cadence_rpm
            ));
        }
        for (key, seconds) in [
            ("seconds", spiral.seconds),
            ("recover_seconds", spiral.recover_seconds),
        ] {
            if !(1..=30).contains(&seconds) {
                return invalid(format!(
                    "spiral.{key} is {seconds}; it must be between 1 and 30"
                ));
            }
        }
        if spiral.ramp_seconds > 120 {
            return invalid(format!(
                "spiral.ramp_seconds is {}; it must be at most 120",
                spiral.ramp_seconds
            ));
        }
        for (key, percent) in [
            ("spiral.resistance_percent", spiral.resistance_percent),
            ("resistance.start_percent", self.resistance.start_percent),
        ] {
            if percent > 100 {
                return invalid(format!("{key} is {percent}; it must be at most 100"));
            }
        }
        if !(1..=50).contains(&self.resistance.step_percent) {
            return invalid(format!(
                "resistance.step_percent is {}; it must be between 1 and 50",
                self.resistance.step_percent
            ));
        }
        let mut used: Vec<(&str, RideKey)> = Vec::new();
        for action in RideKey::ALL {
            let name = self.keys.key(action);
            if !is_key_name(name) {
                return invalid(format!(
                    "keys.{} is \"{name}\"; use A to Z, 0 to 9, F1 to F20, or one of {}",
                    action.setting(),
                    NAMED_KEYS.join(", ")
                ));
            }
            if let Some((_, other)) = used.iter().find(|(used, _)| *used == name) {
                return invalid(format!(
                    "keys.{} and keys.{} are both \"{name}\"; each key does one thing",
                    other.setting(),
                    action.setting()
                ));
            }
            used.push((name, action));
        }
        let model = &self.ai.model;
        let model_ok = model.starts_with("claude-")
            && model
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.');
        if !model_ok {
            return invalid(format!(
                "ai.model is \"{model}\"; it must be a Claude model name like \"{}\"",
                AiSettings::default().model
            ));
        }
        if self.strava.client_id == Some(0) {
            return invalid(
                "strava.client_id is 0; use the Client ID from strava.com/settings/api, or leave \
                 it out"
                    .to_string(),
            );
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
        let spiral = &self.spiral;
        text.push_str("\n[spiral]\n");
        text.push_str(
            "# ERG spiral protection: below cadence_rpm for `seconds`, ERG lets go and the\n\
             # trainer drops to resistance_percent of its resistance range. At or above\n\
             # recover_rpm for recover_seconds, ERG ramps back to the target over ramp_seconds\n\
             # (the same ramp follows a free-ride step and resistance mode).\n",
        );
        text.push_str(&format!("enabled = {}\n", spiral.enabled));
        text.push_str(&format!("cadence_rpm = {}\n", spiral.cadence_rpm));
        text.push_str(&format!("seconds = {}\n", spiral.seconds));
        text.push_str(&format!("recover_rpm = {}\n", spiral.recover_rpm));
        text.push_str(&format!("recover_seconds = {}\n", spiral.recover_seconds));
        text.push_str(&format!(
            "resistance_percent = {}\n",
            spiral.resistance_percent
        ));
        text.push_str(&format!("ramp_seconds = {}\n", spiral.ramp_seconds));
        text.push_str("\n[resistance]\n");
        text.push_str(
            "# Resistance mode (free-ride steps, and when you switch out of ERG), in % of the\n\
             # trainer's resistance range: where it starts, and how much a shift changes it.\n",
        );
        text.push_str(&format!(
            "start_percent = {}\n",
            self.resistance.start_percent
        ));
        text.push_str(&format!(
            "step_percent = {}\n",
            self.resistance.step_percent
        ));
        text.push_str("\n[keys]\n");
        text.push_str(&format!(
            "# Keys during a ride (BikeControl sends them as a keyboard). Use A to Z, 0 to 9,\n\
             # F1 to F20, or one of: {}.\n",
            NAMED_KEYS.join(", ")
        ));
        for action in RideKey::ALL {
            text.push_str(&format!(
                "{} = {}\n",
                action.setting(),
                toml_string(self.keys.key(action))
            ));
        }
        text.push_str("\n[sound]\n");
        text.push_str("# Beep 3, 2, 1 before each workout step, and on the change.\n");
        text.push_str(&format!("interval_beeps = {}\n", self.sound.interval_beeps));
        text.push_str("\n[display]\n");
        text.push_str("# \"dark\" or \"light\"\n");
        text.push_str(&format!("theme = \"{}\"\n", theme_key(self.display.theme)));
        text.push_str("# \"metric\" or \"imperial\"\n");
        text.push_str(&format!("units = \"{}\"\n", units_key(self.display.units)));
        text.push_str("\n[ai]\n");
        text.push_str(
            "# AI features: writing a workout from a request, and a few sentences after a ride.\n\
             # While false, nothing is sent to Anthropic. The API key is kept in the keychain.\n",
        );
        text.push_str(&format!("enabled = {}\n", self.ai.enabled));
        text.push_str(
            "# The Claude model to ask, for example claude-haiku-5-5 or claude-sonnet-5-5.\n",
        );
        text.push_str(&format!("model = {}\n", toml_string(&self.ai.model)));
        text.push_str("\n[intervals]\n");
        text.push_str(
            "# intervals.icu: upload each ride when it's saved, and show today's planned\n\
             # workout. While false, nothing is sent to intervals.icu. The API key is kept in the\n\
             # keychain.\n",
        );
        text.push_str(&format!("enabled = {}\n", self.intervals.enabled));
        text.push_str("\n[strava]\n");
        text.push_str(
            "# Strava: upload each ride when it's saved. While false, nothing is sent to Strava.\n\
             # The client secret and the connection are kept in the keychain.\n",
        );
        text.push_str(&format!("enabled = {}\n", self.strava.enabled));
        text.push_str(
            "# The Client ID of your Strava API application (strava.com/settings/api).\n",
        );
        match self.strava.client_id {
            Some(id) => text.push_str(&format!("client_id = {id}\n")),
            None => text.push_str("# client_id = 12345\n"),
        }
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
        settings.spiral = SpiralSettings {
            enabled: false,
            cadence_rpm: 55,
            seconds: 4,
            recover_rpm: 75,
            recover_seconds: 3,
            resistance_percent: 0,
            ramp_seconds: 0,
        };
        settings.resistance = ResistanceSettings {
            start_percent: 35,
            step_percent: 10,
        };
        settings.keys.skip_step = "F13".to_string();
        settings.keys.end_ride = "Backslash".to_string();
        settings.sound.interval_beeps = false;
        settings.display.theme = Theme::Light;
        settings.display.units = Units::Imperial;
        settings.ai = AiSettings {
            enabled: true,
            model: "claude-sonnet-5-5".to_string(),
        };
        settings.intervals.enabled = true;
        settings.strava = StravaSettings {
            enabled: true,
            client_id: Some(123_456),
        };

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
    fn ai_is_off_by_default_and_the_model_must_be_a_claude_name() {
        let settings = Settings::default();
        assert!(!settings.ai.enabled);
        assert_eq!(settings.ai.model, "claude-haiku-5-5");
        let text = settings.to_toml();
        let ai = &text[text.find("[ai]").unwrap()..];
        assert!(ai.contains("\nenabled = false\n"), "{ai}");
        assert!(ai.contains("\nmodel = \"claude-haiku-5-5\"\n"), "{ai}");

        let on = Settings::from_toml("[ai]\nenabled = true\n").unwrap();
        assert!(on.ai.enabled);
        assert_eq!(on.ai.model, "claude-haiku-5-5");

        for bad in ["gpt-5", "", "claude-haiku 5", "Claude-Haiku-5-5"] {
            let text = format!("[ai]\nmodel = {}\n", toml_string(bad));
            let err = Settings::from_toml(&text).unwrap_err();
            assert!(err.to_string().contains("ai.model"), "{bad}: {err}");
        }
        assert!(Settings::from_toml("[ai]\napi_key = \"x\"\n").is_err());
    }

    #[test]
    fn uploads_are_off_by_default_and_keys_never_go_in_the_file() {
        let settings = Settings::default();
        assert!(!settings.intervals.enabled);
        assert!(!settings.strava.enabled);
        assert_eq!(settings.strava.client_id, None);
        let text = settings.to_toml();
        let intervals = &text[text.find("[intervals]").unwrap()..];
        assert!(intervals.contains("\nenabled = false\n"), "{intervals}");
        let strava = &text[text.find("[strava]").unwrap()..];
        assert!(strava.contains("\nenabled = false\n"), "{strava}");
        assert!(strava.contains("\n# client_id = 12345\n"), "{strava}");
        assert_eq!(Settings::from_toml(&text).unwrap(), settings);

        let on = Settings::from_toml("[strava]\nenabled = true\nclient_id = 98765\n").unwrap();
        assert!(on.strava.enabled);
        assert_eq!(on.strava.client_id, Some(98765));

        let err = Settings::from_toml("[strava]\nclient_id = 0\n").unwrap_err();
        assert!(err.to_string().contains("strava.client_id"), "{err}");
        for secret in [
            "[intervals]\napi_key = \"x\"\n",
            "[intervals]\nathlete_id = \"i1\"\n",
            "[strava]\nclient_secret = \"x\"\n",
            "[strava]\nrefresh_token = \"x\"\n",
        ] {
            assert!(Settings::from_toml(secret).is_err(), "{secret}");
        }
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
            "[spiral]\ncadence_rpm = 20\n",
            "[spiral]\ncadence_rpm = 80\n",
            "[spiral]\nrecover_rpm = 130\n",
            "[spiral]\nseconds = 0\n",
            "[spiral]\nrecover_seconds = 60\n",
            "[spiral]\nresistance_percent = 101\n",
            "[spiral]\nramp_seconds = 300\n",
            "[resistance]\nstart_percent = 150\n",
            "[resistance]\nstep_percent = 0\n",
            "[keys]\nskip_step = \"ArrowUp\"\n",
            "[keys]\nskip_step = \"s\"\n",
            "[keys]\nskip_step = \"F0\"\n",
            "[keys]\nskip_step = \"F21\"\n",
            "[keys]\nskip_step = \"\"\n",
            "[keys]\nskip_step = \"Space\"\n",
        ] {
            let err = Settings::from_toml(text).unwrap_err();
            assert!(matches!(err, SettingsError::Invalid(_)), "{text}: {err}");
        }
    }

    #[test]
    fn key_names_are_letters_digits_f_keys_or_named_keys() {
        for name in [
            "A", "Z", "0", "9", "F1", "F12", "F20", "Space", "PageUp", "Left",
        ] {
            assert!(is_key_name(name), "{name}");
        }
        for name in [
            "", "a", "AB", "F0", "F01", "F21", "Up ", "space", "ArrowUp", "Ä",
        ] {
            assert!(!is_key_name(name), "{name}");
        }
    }

    #[test]
    fn a_key_used_twice_names_both_settings() {
        let err = Settings::from_toml("[keys]\nend_ride = \"S\"\n").unwrap_err();
        assert_eq!(
            err.to_string(),
            "settings.toml has a value that won't work: \
             keys.skip_step and keys.end_ride are both \"S\"; each key does one thing"
        );
    }

    #[test]
    fn every_ride_key_has_its_own_setting_and_default() {
        let keys = KeySettings::default();
        let text = Settings::default().to_toml();
        for (i, action) in RideKey::ALL.iter().enumerate() {
            assert!(
                text.contains(&format!(
                    "\n{} = \"{}\"\n",
                    action.setting(),
                    keys.key(*action)
                )),
                "{action:?}"
            );
            assert!(RideKey::ALL[..i].iter().all(|other| other != action));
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
