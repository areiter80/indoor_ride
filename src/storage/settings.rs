//! `settings.toml` in the data folder: the rider's settings, the power limits, the zones,
//! ERG spiral protection, the virtual gears, heart-rate rides, the ride's keys and sounds,
//! whether the AI features are on, and where rides are uploaded.
//!
//! Every default is defined once, in the `Default` impls here. The file is written with
//! comments so it can be edited by hand. Unknown keys are an error, not ignored, so a typo
//! in a power limit can't silently fall back to the default.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::config::{Theme, Units, UserProfile};
use crate::gearing::Drivetrain;
use crate::metrics::workout_stats::ZoneBounds;

/// Everything in `settings.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub rider: RiderSettings,
    pub power_limits: PowerLimitSettings,
    pub zones: ZoneSettings,
    pub spiral: SpiralSettings,
    pub pedaling: PedalingSettings,
    pub gears: GearSettings,
    pub heart_rate_mode: HeartRateModeSettings,
    pub keys: KeySettings,
    pub controller: ControllerSettings,
    pub sound: SoundSettings,
    pub display: DisplaySettings,
    pub ai: AiSettings,
    pub intervals: IntervalsSettings,
    pub strava: StravaSettings,
    pub ftp: FtpSettings,
    pub planner: PlannerSettings,
    /// Phase 4's resistance mode, which the virtual gears replaced: still read, so an
    /// older file loads, and never written again.
    #[serde(rename = "resistance", skip_serializing)]
    pub retired_resistance: Option<toml::Table>,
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

/// Virtual gears: free-ride steps, gears mode in a workout, and gear rides. The trainer
/// holds the power the gear needs at the rider's cadence on a road whose grade the rider
/// sets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GearSettings {
    /// Chainring teeth, 1 to 3 of them.
    pub chainrings: Vec<u16>,
    /// Cog teeth, 1 to 60 of them. Every chainring and cog together is a gear.
    pub cassette: Vec<u16>,
    pub wheel_circumference_mm: u16,
    /// The gear a ride starts in; 1 is the easiest.
    pub start_gear: u16,
    /// Added to the rider's weight for the climbing and rolling sums.
    pub bike_weight_kg: f32,
    /// Rolling resistance coefficient.
    pub rolling_resistance: f64,
    /// Air drag, CdA × air density, in kg/m.
    pub air_drag_kg_per_m: f64,
    /// How much one press of the grade keys changes the grade.
    pub grade_step_percent: f64,
    /// The grade goes from minus this to this.
    pub max_grade_percent: f64,
    /// How fast the target may follow the cadence, in watts per second. A shift isn't
    /// held back.
    pub max_change_watts_per_second: u16,
}

/// Heart-rate rides: ERG watts move slowly to hold a heart rate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HeartRateModeSettings {
    /// The heart rate the ride setup offers first, in bpm.
    pub target_bpm: u8,
    /// Where the watts start, in % of FTP.
    pub start_percent_ftp: u16,
    /// The watts stay between these, in % of FTP (and never above the steady max).
    pub min_percent_ftp: u16,
    pub max_percent_ftp: u16,
    /// At most one change this often, in seconds.
    pub adjust_seconds: u32,
    /// A change raises the watts by at most this; it may lower them by twice this.
    pub step_watts: u16,
    /// Within this many bpm of the target, nothing changes.
    pub deadband_bpm: u8,
    /// Without a heart rate for this long, the watts drop back to the start.
    pub no_heart_rate_seconds: u32,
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
    GradeUp,
    GradeDown,
    SwitchMode,
    EndRide,
    DismissMessages,
}

impl RideKey {
    pub const ALL: [RideKey; 13] = [
        RideKey::PauseResume,
        RideKey::SkipStep,
        RideKey::IntensityUp1,
        RideKey::IntensityDown1,
        RideKey::IntensityUp5,
        RideKey::IntensityDown5,
        RideKey::ShiftUp,
        RideKey::ShiftDown,
        RideKey::GradeUp,
        RideKey::GradeDown,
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
            RideKey::GradeUp => "grade_up",
            RideKey::GradeDown => "grade_down",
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
            RideKey::IntensityUp1 => "Intensity +1% (heart-rate ride: +1 bpm)",
            RideKey::IntensityDown1 => "Intensity -1% (heart-rate ride: -1 bpm)",
            RideKey::IntensityUp5 => "Intensity +5% (heart-rate ride: +5 bpm)",
            RideKey::IntensityDown5 => "Intensity -5% (heart-rate ride: -5 bpm)",
            RideKey::ShiftUp => "Shift up (harder gear)",
            RideKey::ShiftDown => "Shift down (easier gear)",
            RideKey::GradeUp => "Grade up (in gears)",
            RideKey::GradeDown => "Grade down (in gears)",
            RideKey::SwitchMode => "Switch ERG / gears",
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
    pub grade_up: String,
    pub grade_down: String,
    pub switch_mode: String,
    pub end_ride: String,
    pub dismiss_messages: String,
}

/// What a controller button can do in a ride: any ride key's action, or pause only or
/// resume only (OpenBikeControl has a button for each).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ButtonAction {
    Key(RideKey),
    Pause,
    Resume,
}

impl ButtonAction {
    /// Every action, in the order `settings.toml` lists them.
    pub fn all() -> impl Iterator<Item = ButtonAction> {
        RideKey::ALL
            .into_iter()
            .map(ButtonAction::Key)
            .chain([ButtonAction::Pause, ButtonAction::Resume])
    }

    /// Its name in `settings.toml`.
    pub fn setting(self) -> &'static str {
        match self {
            ButtonAction::Key(key) => key.setting(),
            ButtonAction::Pause => "pause",
            ButtonAction::Resume => "resume",
        }
    }

    /// Whether it only means something in gears mode (or a free-ride step).
    fn gears_only(self) -> bool {
        matches!(
            self,
            ButtonAction::Key(
                RideKey::ShiftUp | RideKey::ShiftDown | RideKey::GradeUp | RideKey::GradeDown
            )
        )
    }

    /// Whether gears mode has a better use for the press (shifting).
    fn erg_first(self) -> bool {
        matches!(
            self,
            ButtonAction::Key(
                RideKey::IntensityUp1
                    | RideKey::IntensityDown1
                    | RideKey::IntensityUp5
                    | RideKey::IntensityDown5
            )
        )
    }
}

/// The buttons of an OpenBikeControl controller (BikeControl over Bluetooth): for each
/// action, the button ids that do it. Ids are from the protocol's button table, e.g. 0x01
/// Shift Up, 0x30 Increase Difficulty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ControllerSettings {
    pub pause_resume: Vec<u8>,
    pub skip_step: Vec<u8>,
    pub intensity_up_1: Vec<u8>,
    pub intensity_down_1: Vec<u8>,
    pub intensity_up_5: Vec<u8>,
    pub intensity_down_5: Vec<u8>,
    pub shift_up: Vec<u8>,
    pub shift_down: Vec<u8>,
    pub grade_up: Vec<u8>,
    pub grade_down: Vec<u8>,
    pub switch_mode: Vec<u8>,
    pub end_ride: Vec<u8>,
    pub dismiss_messages: Vec<u8>,
    pub pause: Vec<u8>,
    pub resume: Vec<u8>,
}

impl ControllerSettings {
    /// The button ids for `action`.
    pub fn ids(&self, action: ButtonAction) -> &[u8] {
        match action {
            ButtonAction::Key(key) => match key {
                RideKey::PauseResume => &self.pause_resume,
                RideKey::SkipStep => &self.skip_step,
                RideKey::IntensityUp1 => &self.intensity_up_1,
                RideKey::IntensityDown1 => &self.intensity_down_1,
                RideKey::IntensityUp5 => &self.intensity_up_5,
                RideKey::IntensityDown5 => &self.intensity_down_5,
                RideKey::ShiftUp => &self.shift_up,
                RideKey::ShiftDown => &self.shift_down,
                RideKey::GradeUp => &self.grade_up,
                RideKey::GradeDown => &self.grade_down,
                RideKey::SwitchMode => &self.switch_mode,
                RideKey::EndRide => &self.end_ride,
                RideKey::DismissMessages => &self.dismiss_messages,
            },
            ButtonAction::Pause => &self.pause,
            ButtonAction::Resume => &self.resume,
        }
    }

    /// What button `id` does, if anything.
    pub fn action(&self, id: u8) -> Option<ButtonAction> {
        ButtonAction::all().find(|action| self.ids(*action).contains(&id))
    }

    /// Every button id that does something, lowest first: what the app tells the
    /// controller it uses.
    pub fn used_ids(&self) -> Vec<u8> {
        let mut ids: Vec<u8> = ButtonAction::all()
            .flat_map(|action| self.ids(action).iter().copied())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// The one action for a press that sent the buttons `ids` together. BikeControl can
    /// send several ids for one physical button (Shift Up, Increase Difficulty and Select,
    /// say) and leave the app to pick: in gears mode a shift beats an intensity change,
    /// otherwise the other way round, and then the first id the message listed wins.
    pub fn action_for_press(&self, ids: &[u8], in_gears: bool) -> Option<ButtonAction> {
        let actions: Vec<ButtonAction> = ids.iter().filter_map(|id| self.action(*id)).collect();
        let suits = |action: &&ButtonAction| {
            if in_gears {
                !action.erg_first()
            } else {
                !action.gears_only()
            }
        };
        actions
            .iter()
            .find(suits)
            .or_else(|| actions.first())
            .copied()
    }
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
            RideKey::GradeUp => &self.grade_up,
            RideKey::GradeDown => &self.grade_down,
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

/// Starting and pausing the ride clock by pedaling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PedalingSettings {
    /// A ride waits, at a light load, until the rider pedals.
    pub wait_to_start: bool,
    /// The clock stops when the rider stops pedaling, and pedaling starts it again (also
    /// after a pause by hand).
    pub auto_pause: bool,
    /// Pedaling means at least this cadence...
    pub start_rpm: u8,
    /// ...for this many seconds.
    pub start_seconds: u32,
    /// No cadence for this many seconds pauses the clock.
    pub stop_seconds: u32,
}

impl Default for PedalingSettings {
    fn default() -> Self {
        Self {
            wait_to_start: true,
            auto_pause: true,
            start_rpm: 70,
            start_seconds: 2,
            stop_seconds: 5,
        }
    }
}

/// FTP suggestions from intervals.icu's eFTP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FtpSettings {
    /// Suggest raising the FTP when intervals.icu's eFTP is at least this many percent
    /// above it.
    pub suggest_above_percent: u8,
}

impl Default for FtpSettings {
    fn default() -> Self {
        Self {
            suggest_above_percent: 2,
        }
    }
}

/// The weekly planner's starting values, which the planner screen can change per week.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlannerSettings {
    /// The week's training-stress target.
    pub weekly_tss: u16,
    /// Minutes free to ride each day, Monday first; 0 is a rest day.
    pub day_minutes: [u16; 7],
    /// A workout at or above this intensity factor (% of FTP) counts as hard; the planner
    /// avoids hard days back to back.
    pub hard_intensity_percent: u8,
}

impl Default for PlannerSettings {
    fn default() -> Self {
        Self {
            weekly_tss: 350,
            day_minutes: [0, 60, 60, 0, 60, 90, 90],
            hard_intensity_percent: 85,
        }
    }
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

impl Default for GearSettings {
    fn default() -> Self {
        // One chainring and a wide virtual cassette: 22 gears, each 5-10% harder than
        // the one before, from about 1:1 for steep climbs to 50x11.
        Self {
            chainrings: vec![50],
            cassette: vec![
                11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 23, 25, 27, 29, 31, 34, 37, 40, 44, 48,
                52,
            ],
            wheel_circumference_mm: 2105,
            start_gear: 10,
            bike_weight_kg: 9.0,
            rolling_resistance: 0.004,
            air_drag_kg_per_m: 0.51,
            grade_step_percent: 0.5,
            max_grade_percent: 15.0,
            max_change_watts_per_second: 100,
        }
    }
}

impl GearSettings {
    /// The drivetrain these describe (checked when the settings were read).
    pub fn drivetrain(&self) -> Result<Drivetrain, String> {
        Drivetrain::new(
            &self.chainrings,
            &self.cassette,
            self.wheel_circumference_mm,
        )
        .map_err(|e| e.to_string())
    }
}

impl Default for HeartRateModeSettings {
    fn default() -> Self {
        Self {
            target_bpm: 130,
            start_percent_ftp: 55,
            min_percent_ftp: 40,
            max_percent_ftp: 100,
            adjust_seconds: 20,
            step_watts: 5,
            deadband_bpm: 2,
            no_heart_rate_seconds: 10,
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
            grade_up: key("Equals"),
            grade_down: key("Minus"),
            switch_mode: key("M"),
            end_ride: key("E"),
            dismiss_messages: key("D"),
        }
    }
}

impl Default for ControllerSettings {
    fn default() -> Self {
        Self {
            pause_resume: Vec::new(),
            skip_step: vec![0x32],
            intensity_up_1: vec![0x30],
            intensity_down_1: vec![0x31],
            intensity_up_5: Vec::new(),
            intensity_down_5: Vec::new(),
            shift_up: vec![0x01],
            shift_down: vec![0x02],
            grade_up: Vec::new(),
            grade_down: Vec::new(),
            switch_mode: vec![0x38],
            end_ride: Vec::new(),
            dismiss_messages: Vec::new(),
            pause: vec![0x33],
            resume: vec![0x34],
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
        if spiral.resistance_percent > 100 {
            return invalid(format!(
                "spiral.resistance_percent is {}; it must be at most 100",
                spiral.resistance_percent
            ));
        }
        self.validate_gears()?;
        self.validate_heart_rate_mode()?;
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
        let mut used: Vec<(u8, ButtonAction)> = Vec::new();
        for action in ButtonAction::all() {
            for &id in self.controller.ids(action) {
                if id == 0 {
                    return invalid(format!(
                        "controller.{} has button 0x00, which isn't a button; use 0x01 to 0xff",
                        action.setting()
                    ));
                }
                if let Some((_, other)) = used.iter().find(|(used, _)| *used == id) {
                    return invalid(format!(
                        "controller.{} and controller.{} both have button {id:#04x}; each \
                         button does one thing",
                        other.setting(),
                        action.setting()
                    ));
                }
                used.push((id, action));
            }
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
        let pedaling = &self.pedaling;
        if !(30..=120).contains(&pedaling.start_rpm) {
            return invalid(format!(
                "pedaling.start_rpm is {}; it must be between 30 and 120",
                pedaling.start_rpm
            ));
        }
        if !(1..=10).contains(&pedaling.start_seconds) {
            return invalid(format!(
                "pedaling.start_seconds is {}; it must be between 1 and 10",
                pedaling.start_seconds
            ));
        }
        if !(2..=60).contains(&pedaling.stop_seconds) {
            return invalid(format!(
                "pedaling.stop_seconds is {}; it must be between 2 and 60",
                pedaling.stop_seconds
            ));
        }
        if !(1..=20).contains(&self.ftp.suggest_above_percent) {
            return invalid(format!(
                "ftp.suggest_above_percent is {}; it must be between 1 and 20",
                self.ftp.suggest_above_percent
            ));
        }
        let planner = &self.planner;
        if !(10..=2000).contains(&planner.weekly_tss) {
            return invalid(format!(
                "planner.weekly_tss is {}; it must be between 10 and 2000",
                planner.weekly_tss
            ));
        }
        if planner.day_minutes.iter().any(|m| *m > 480) {
            return invalid(format!(
                "planner.day_minutes is {:?}; each day must be at most 480 minutes",
                planner.day_minutes
            ));
        }
        if !(60..=120).contains(&planner.hard_intensity_percent) {
            return invalid(format!(
                "planner.hard_intensity_percent is {}; it must be between 60 and 120",
                planner.hard_intensity_percent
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

    /// The virtual gears.
    fn validate_gears(&self) -> Result<(), SettingsError> {
        let invalid = |message: String| Err(SettingsError::Invalid(message));
        let gears = &self.gears;
        let drivetrain = match gears.drivetrain() {
            Ok(drivetrain) => drivetrain,
            Err(e) => {
                return invalid(format!(
                    "gears.chainrings, gears.cassette and gears.wheel_circumference_mm don't \
                     make a bike: {e}"
                ))
            }
        };
        let count = drivetrain.gear_count();
        if !(1..=count).contains(&usize::from(gears.start_gear)) {
            return invalid(format!(
                "gears.start_gear is {}; it must be between 1 and {count}, the number of gears",
                gears.start_gear
            ));
        }
        let ranges: [(&str, f64, f64, f64); 5] = [
            ("bike_weight_kg", f64::from(gears.bike_weight_kg), 0.0, 50.0),
            ("rolling_resistance", gears.rolling_resistance, 0.001, 0.05),
            ("air_drag_kg_per_m", gears.air_drag_kg_per_m, 0.1, 2.0),
            ("grade_step_percent", gears.grade_step_percent, 0.1, 5.0),
            ("max_grade_percent", gears.max_grade_percent, 1.0, 25.0),
        ];
        for (key, value, low, high) in ranges {
            if !(low..=high).contains(&value) {
                return invalid(format!(
                    "gears.{key} is {value}; it must be between {low} and {high}"
                ));
            }
        }
        if !(10..=1000).contains(&gears.max_change_watts_per_second) {
            return invalid(format!(
                "gears.max_change_watts_per_second is {}; it must be between 10 and 1000",
                gears.max_change_watts_per_second
            ));
        }
        Ok(())
    }

    /// Heart-rate rides.
    fn validate_heart_rate_mode(&self) -> Result<(), SettingsError> {
        let invalid = |message: String| Err(SettingsError::Invalid(message));
        let hr = &self.heart_rate_mode;
        if !(60..=220).contains(&hr.target_bpm) {
            return invalid(format!(
                "heart_rate_mode.target_bpm is {}; it must be between 60 and 220",
                hr.target_bpm
            ));
        }
        let steady_max = self.power_limits.steady_max_percent_ftp;
        if !(10..=steady_max).contains(&hr.max_percent_ftp) {
            return invalid(format!(
                "heart_rate_mode.max_percent_ftp is {}; it must be between 10 and the steady \
                 max ({steady_max})",
                hr.max_percent_ftp
            ));
        }
        if !(10..=hr.max_percent_ftp).contains(&hr.min_percent_ftp) {
            return invalid(format!(
                "heart_rate_mode.min_percent_ftp is {}; it must be between 10 and \
                 max_percent_ftp ({})",
                hr.min_percent_ftp, hr.max_percent_ftp
            ));
        }
        if !(hr.min_percent_ftp..=hr.max_percent_ftp).contains(&hr.start_percent_ftp) {
            return invalid(format!(
                "heart_rate_mode.start_percent_ftp is {}; it must be from min_percent_ftp ({}) \
                 to max_percent_ftp ({})",
                hr.start_percent_ftp, hr.min_percent_ftp, hr.max_percent_ftp
            ));
        }
        let checks: [(&str, u32, u32, u32); 4] = [
            ("adjust_seconds", hr.adjust_seconds, 10, 120),
            ("step_watts", u32::from(hr.step_watts), 1, 25),
            ("deadband_bpm", u32::from(hr.deadband_bpm), 0, 10),
            ("no_heart_rate_seconds", hr.no_heart_rate_seconds, 3, 60),
        ];
        for (key, value, low, high) in checks {
            if !(low..=high).contains(&value) {
                return invalid(format!(
                    "heart_rate_mode.{key} is {value}; it must be between {low} and {high}"
                ));
            }
        }
        Ok(())
    }

    /// Watts for `percent` of the rider's FTP.
    pub fn percent_ftp_watts(&self, percent: u16) -> u16 {
        let watts = (u32::from(self.rider.ftp_watts) * u32::from(percent) + 50) / 100;
        u16::try_from(watts).unwrap_or(u16::MAX)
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
        let pedaling = &self.pedaling;
        text.push_str("\n[pedaling]\n");
        text.push_str(
            "# Pedaling starts the clock: at or above start_rpm for start_seconds. With\n\
             # wait_to_start, a ride waits at a light load until you pedal. With auto_pause, no\n\
             # cadence for stop_seconds pauses the clock (the trainer drops to the low target),\n\
             # and pedaling again carries on, also after a pause by hand once you've slowed\n\
             # below start_rpm. ERG then ramps back to the target over [spiral] ramp_seconds.\n",
        );
        text.push_str(&format!("wait_to_start = {}\n", pedaling.wait_to_start));
        text.push_str(&format!("auto_pause = {}\n", pedaling.auto_pause));
        text.push_str(&format!("start_rpm = {}\n", pedaling.start_rpm));
        text.push_str(&format!("start_seconds = {}\n", pedaling.start_seconds));
        text.push_str(&format!("stop_seconds = {}\n", pedaling.stop_seconds));
        let gears = &self.gears;
        text.push_str("\n[gears]\n");
        text.push_str(
            "# Virtual gears, for free-ride steps, gears mode (switch out of ERG) and gear\n\
             # rides. The trainer holds the power the gear needs at your cadence on a road\n\
             # whose grade you set; a shift moves one gear. Like a real bike: every chainring\n\
             # with every cog is a gear, easiest first.\n",
        );
        text.push_str(&format!("chainrings = {:?}\n", gears.chainrings));
        text.push_str(&format!("cassette = {:?}\n", gears.cassette));
        text.push_str(&format!(
            "wheel_circumference_mm = {}\n",
            gears.wheel_circumference_mm
        ));
        text.push_str("# The gear a ride starts in; 1 is the easiest.\n");
        text.push_str(&format!("start_gear = {}\n", gears.start_gear));
        text.push_str("# Added to your weight from [rider] for climbing and rolling.\n");
        text.push_str(&format!("bike_weight_kg = {:?}\n", gears.bike_weight_kg));
        text.push_str(
            "# The road: rolling resistance, and air drag (CdA times air density) in kg/m.\n",
        );
        text.push_str(&format!(
            "rolling_resistance = {:?}\n",
            gears.rolling_resistance
        ));
        text.push_str(&format!(
            "air_drag_kg_per_m = {:?}\n",
            gears.air_drag_kg_per_m
        ));
        text.push_str(
            "# One press of the grade keys changes the grade by this; it goes from minus\n\
             # max_grade_percent to max_grade_percent.\n",
        );
        text.push_str(&format!(
            "grade_step_percent = {:?}\n",
            gears.grade_step_percent
        ));
        text.push_str(&format!(
            "max_grade_percent = {:?}\n",
            gears.max_grade_percent
        ));
        text.push_str(
            "# How fast the target follows your cadence, in watts per second (a shift is\n\
             # felt at once). Targets made here never go above the steady max.\n",
        );
        text.push_str(&format!(
            "max_change_watts_per_second = {}\n",
            gears.max_change_watts_per_second
        ));
        let hr = &self.heart_rate_mode;
        text.push_str("\n[heart_rate_mode]\n");
        text.push_str(
            "# Heart-rate rides: ERG watts move slowly to hold a heart rate. At most one change\n\
             # every adjust_seconds: up by at most step_watts, down by at most twice that, and\n\
             # none within deadband_bpm of the target. Watts stay between min_percent_ftp and\n\
             # max_percent_ftp, never above the steady max. Without a heart rate for\n\
             # no_heart_rate_seconds, they drop back to start_percent_ftp.\n",
        );
        text.push_str("# The heart rate the ride setup offers first, in bpm.\n");
        text.push_str(&format!("target_bpm = {}\n", hr.target_bpm));
        text.push_str(&format!("start_percent_ftp = {}\n", hr.start_percent_ftp));
        text.push_str(&format!("min_percent_ftp = {}\n", hr.min_percent_ftp));
        text.push_str(&format!("max_percent_ftp = {}\n", hr.max_percent_ftp));
        text.push_str(&format!("adjust_seconds = {}\n", hr.adjust_seconds));
        text.push_str(&format!("step_watts = {}\n", hr.step_watts));
        text.push_str(&format!("deadband_bpm = {}\n", hr.deadband_bpm));
        text.push_str(&format!(
            "no_heart_rate_seconds = {}\n",
            hr.no_heart_rate_seconds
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
        text.push_str("\n[controller]\n");
        text.push_str(
            "# Buttons of an OpenBikeControl controller (BikeControl over Bluetooth): the\n\
             # button ids that do each action, from the protocol's table (0x01 Shift Up, 0x02\n\
             # Shift Down, 0x30 Increase Difficulty, 0x31 Decrease Difficulty, 0x32 Skip\n\
             # Interval, 0x33 Pause, 0x34 Resume, 0x38 Change Mode, 0x10 to 0x17 navigation).\n\
             # pause only pauses and resume only resumes; pause_resume does either. An id may\n\
             # do one action. [] leaves an action without a button.\n",
        );
        for action in ButtonAction::all() {
            let ids: Vec<String> = self
                .controller
                .ids(action)
                .iter()
                .map(|id| format!("{id:#04x}"))
                .collect();
            text.push_str(&format!("{} = [{}]\n", action.setting(), ids.join(", ")));
        }
        text.push_str("\n[sound]\n");
        text.push_str("# Beep 3, 2, 1 before each workout step, and on the change.\n");
        text.push_str(&format!("interval_beeps = {}\n", self.sound.interval_beeps));
        text.push_str("\n[display]\n");
        text.push_str("# \"dark\", \"light\", or \"system\" to follow the computer's appearance\n");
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
        text.push_str("\n[ftp]\n");
        text.push_str(
            "# Suggest raising your FTP when intervals.icu's eFTP is at least this many percent\n\
             # above it. You approve each change; every change is kept in ftp-history.csv.\n",
        );
        text.push_str(&format!(
            "suggest_above_percent = {}\n",
            self.ftp.suggest_above_percent
        ));
        text.push_str("\n[planner]\n");
        text.push_str(
            "# The weekly planner's starting values; you can change them for each week.\n",
        );
        text.push_str("# The week's training-stress (TSS) target.\n");
        text.push_str(&format!("weekly_tss = {}\n", self.planner.weekly_tss));
        text.push_str("# Minutes free to ride each day, Monday to Sunday; 0 is a rest day.\n");
        let minutes: Vec<String> = self
            .planner
            .day_minutes
            .iter()
            .map(u16::to_string)
            .collect();
        text.push_str(&format!("day_minutes = [{}]\n", minutes.join(", ")));
        text.push_str(
            "# Workouts at or above this intensity (% of FTP) are hard; the planner avoids\n\
             # hard days back to back.\n",
        );
        text.push_str(&format!(
            "hard_intensity_percent = {}\n",
            self.planner.hard_intensity_percent
        ));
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
        Theme::System => "system",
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
        settings.gears = GearSettings {
            chainrings: vec![50, 34],
            cassette: vec![11, 12, 13, 14, 15, 17, 19, 21, 24, 28],
            wheel_circumference_mm: 2096,
            start_gear: 12,
            bike_weight_kg: 8.5,
            rolling_resistance: 0.005,
            air_drag_kg_per_m: 0.45,
            grade_step_percent: 1.0,
            max_grade_percent: 12.0,
            max_change_watts_per_second: 60,
        };
        settings.controller.grade_up = vec![0x10];
        settings.controller.pause_resume = vec![0x33, 0xa0];
        settings.controller.pause = Vec::new();
        settings.heart_rate_mode = HeartRateModeSettings {
            target_bpm: 142,
            start_percent_ftp: 60,
            min_percent_ftp: 45,
            max_percent_ftp: 90,
            adjust_seconds: 15,
            step_watts: 4,
            deadband_bpm: 3,
            no_heart_rate_seconds: 8,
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

        let err = Settings::from_toml("[ftp]\nsuggest_above_percent = 0\n").unwrap_err();
        assert!(
            err.to_string().contains("ftp.suggest_above_percent"),
            "{err}"
        );
        let err =
            Settings::from_toml("[planner]\nday_minutes = [0, 0, 0, 0, 0, 0, 600]\n").unwrap_err();
        assert!(err.to_string().contains("planner.day_minutes"), "{err}");
        let planned = Settings::from_toml(
            "[planner]\nweekly_tss = 420\nday_minutes = [60, 0, 60, 0, 60, 120, 120]\n",
        )
        .unwrap();
        assert_eq!(planned.planner.weekly_tss, 420);
        assert_eq!(Settings::from_toml(&planned.to_toml()).unwrap(), planned);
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
    fn the_retired_resistance_section_still_loads_and_is_not_written() {
        let old =
            "[resistance]\nstart_percent = 20\nstep_percent = 5\n\n[rider]\nftp_watts = 175\n";
        let settings = Settings::from_toml(old).unwrap();
        assert_eq!(settings.rider.ftp_watts, 175);
        assert!(settings.retired_resistance.is_some());
        let text = settings.to_toml();
        assert!(!text.contains("[resistance]"), "{text}");
        assert!(!text.contains("start_percent ="), "{text}");
        let again = Settings::from_toml(&text).unwrap();
        assert_eq!(again.retired_resistance, None);
        assert_eq!(again.rider, settings.rider);
    }

    #[test]
    fn the_default_gears_are_22_even_steps_and_start_easy() {
        let gears = GearSettings::default();
        let drivetrain = gears.drivetrain().unwrap();
        let list = drivetrain.gears();
        assert_eq!(list.len(), 22);
        for pair in list.windows(2) {
            let step = pair[1].ratio / pair[0].ratio - 1.0;
            assert!((0.04..=0.11).contains(&step), "{step} at {:?}", pair[1]);
        }
        // Gear 10 is 50x25: about 23 km/h at 90 rpm.
        let start = list[usize::from(gears.start_gear) - 1];
        assert_eq!((start.chainring, start.cog), (50, 25));
        let kmh = drivetrain.speed_kmh(&start, 90.0);
        assert!((22.0..24.0).contains(&kmh), "{kmh}");
        let text = Settings::default().to_toml();
        assert!(text.contains("\n[gears]\n"), "{text}");
        assert!(text.contains("\nchainrings = [50]\n"), "{text}");
        assert!(
            text.contains("\ngrade_up = \"Equals\"\ngrade_down = \"Minus\"\n"),
            "{text}"
        );
    }

    #[test]
    fn percent_of_ftp_rounds_to_the_nearest_watt() {
        let mut settings = Settings::default();
        settings.rider.ftp_watts = 175;
        assert_eq!(settings.percent_ftp_watts(55), 96);
        assert_eq!(settings.percent_ftp_watts(100), 175);
    }

    #[test]
    fn controller_buttons_are_read_in_hex_and_each_does_one_thing() {
        let settings =
            Settings::from_toml("[controller]\nshift_up = [0x01, 0x10]\ngrade_up = []\n").unwrap();
        assert_eq!(
            settings.controller.action(0x10),
            Some(ButtonAction::Key(RideKey::ShiftUp))
        );
        assert_eq!(settings.controller.action(0x33), Some(ButtonAction::Pause));
        assert_eq!(settings.controller.action(0x14), None);

        let err = Settings::from_toml("[controller]\ngrade_up = [0x01]\n").unwrap_err();
        assert!(err.to_string().contains("controller.shift_up"), "{err}");
        assert!(Settings::from_toml("[controller]\npause = [0]\n").is_err());
        assert!(Settings::from_toml("[controller]\npause = [256]\n").is_err());
    }

    #[test]
    fn the_controller_is_told_every_button_that_does_something() {
        assert_eq!(
            ControllerSettings::default().used_ids(),
            vec![0x01, 0x02, 0x30, 0x31, 0x32, 0x33, 0x34, 0x38]
        );
    }

    #[test]
    fn one_press_of_several_buttons_does_what_suits_the_mode() {
        let buttons = ControllerSettings::default();
        // BikeControl's "plus": Shift Up, Increase Difficulty and Select at once.
        let plus = [0x01, 0x30, 0x14];
        assert_eq!(
            buttons.action_for_press(&plus, true),
            Some(ButtonAction::Key(RideKey::ShiftUp))
        );
        assert_eq!(
            buttons.action_for_press(&plus, false),
            Some(ButtonAction::Key(RideKey::IntensityUp1))
        );
        // Listed the other way round, the mode still decides.
        assert_eq!(
            buttons.action_for_press(&[0x30, 0x01], true),
            Some(ButtonAction::Key(RideKey::ShiftUp))
        );
        // A lone button does its action whatever the mode; the ride decides if it can.
        assert_eq!(
            buttons.action_for_press(&[0x01], false),
            Some(ButtonAction::Key(RideKey::ShiftUp))
        );
        assert_eq!(
            buttons.action_for_press(&[0x33, 0x32], false),
            Some(ButtonAction::Pause)
        );
        assert_eq!(buttons.action_for_press(&[0x14, 0x99], true), None);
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
            "[pedaling]\nstart_rpm = 10\n",
            "[pedaling]\nstart_seconds = 0\n",
            "[pedaling]\nstop_seconds = 1\n",
            "[gears]\nchainrings = []\n",
            "[gears]\ncassette = [11, 11]\n",
            "[gears]\ncassette = [5, 11]\n",
            "[gears]\nwheel_circumference_mm = 900\n",
            "[gears]\nstart_gear = 0\n",
            "[gears]\nstart_gear = 23\n",
            "[gears]\nbike_weight_kg = 80.0\n",
            "[gears]\nrolling_resistance = 0.5\n",
            "[gears]\nair_drag_kg_per_m = 0.0\n",
            "[gears]\ngrade_step_percent = 0.0\n",
            "[gears]\nmax_grade_percent = 40.0\n",
            "[gears]\nmax_change_watts_per_second = 5\n",
            "[heart_rate_mode]\ntarget_bpm = 40\n",
            "[heart_rate_mode]\nmax_percent_ftp = 160\n",
            "[heart_rate_mode]\nmin_percent_ftp = 120\n",
            "[heart_rate_mode]\nstart_percent_ftp = 30\n",
            "[heart_rate_mode]\nadjust_seconds = 5\n",
            "[heart_rate_mode]\nstep_watts = 0\n",
            "[heart_rate_mode]\ndeadband_bpm = 20\n",
            "[heart_rate_mode]\nno_heart_rate_seconds = 1\n",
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

    #[test]
    fn the_theme_can_follow_the_system() {
        let mut settings = Settings::default();
        settings.display.theme = Theme::System;
        let text = settings.to_toml();
        assert!(text.contains("theme = \"system\""), "{text}");
        assert_eq!(
            Settings::from_toml(&text).unwrap().display.theme,
            Theme::System
        );
    }
}
