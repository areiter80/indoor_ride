//! User profile and application configuration.
//!
//! T010: Implement Config loading from TOML
//! T016: Define UserProfile struct with FTP, zones, preferences
//! T008: Add CompanionConfig for mobile companion app settings

use crate::audio::AudioConfig;
use crate::companion::types::CompanionConfig;
use crate::integrations::mqtt::MqttConfig;
use crate::metrics::zones::{CadenceZones, HRZones, PowerZones};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

/// Unit system preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Units {
    /// Metric units (km/h, kg, km)
    #[default]
    Metric,
    /// Imperial units (mph, lbs, miles)
    Imperial,
}

impl std::fmt::Display for Units {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Units::Metric => write!(f, "Metric"),
            Units::Imperial => write!(f, "Imperial"),
        }
    }
}

impl Units {
    // Conversion constants
    const KM_TO_MILES: f64 = 0.621371;
    const METERS_TO_FEET: f64 = 3.28084;
    const KG_TO_LBS: f64 = 2.20462;

    /// Convert speed from m/s to display units.
    /// Returns (value, unit_label)
    pub fn format_speed(&self, meters_per_second: f64) -> (f64, &'static str) {
        match self {
            Units::Metric => {
                let kmh = meters_per_second * 3.6;
                (kmh, "km/h")
            }
            Units::Imperial => {
                let mph = meters_per_second * 3.6 * Self::KM_TO_MILES;
                (mph, "mph")
            }
        }
    }

    /// Convert distance from meters to display units.
    /// Returns (value, unit_label)
    pub fn format_distance(&self, meters: f64) -> (f64, &'static str) {
        match self {
            Units::Metric => {
                if meters < 1000.0 {
                    (meters, "m")
                } else {
                    (meters / 1000.0, "km")
                }
            }
            Units::Imperial => {
                let miles = meters / 1000.0 * Self::KM_TO_MILES;
                if miles < 0.1 {
                    let feet = meters * Self::METERS_TO_FEET;
                    (feet, "ft")
                } else {
                    (miles, "mi")
                }
            }
        }
    }

    /// Convert elevation from meters to display units.
    /// Returns (value, unit_label)
    pub fn format_elevation(&self, meters: f64) -> (f64, &'static str) {
        match self {
            Units::Metric => (meters, "m"),
            Units::Imperial => {
                let feet = meters * Self::METERS_TO_FEET;
                (feet, "ft")
            }
        }
    }

    /// Convert weight from kg to display units.
    /// Returns (value, unit_label)
    pub fn format_weight(&self, kilograms: f64) -> (f64, &'static str) {
        match self {
            Units::Metric => (kilograms, "kg"),
            Units::Imperial => {
                let lbs = kilograms * Self::KG_TO_LBS;
                (lbs, "lbs")
            }
        }
    }

    /// Convert temperature from Celsius to display units.
    /// Returns (value, unit_label)
    pub fn format_temperature(&self, celsius: f64) -> (f64, &'static str) {
        match self {
            Units::Metric => (celsius, "°C"),
            Units::Imperial => {
                let fahrenheit = celsius * 9.0 / 5.0 + 32.0;
                (fahrenheit, "°F")
            }
        }
    }

    /// Get the speed unit label.
    pub fn speed_unit(&self) -> &'static str {
        match self {
            Units::Metric => "km/h",
            Units::Imperial => "mph",
        }
    }

    /// Get the distance unit label (for longer distances).
    pub fn distance_unit(&self) -> &'static str {
        match self {
            Units::Metric => "km",
            Units::Imperial => "mi",
        }
    }

    /// Get the elevation unit label.
    pub fn elevation_unit(&self) -> &'static str {
        match self {
            Units::Metric => "m",
            Units::Imperial => "ft",
        }
    }

    /// Get the weight unit label.
    pub fn weight_unit(&self) -> &'static str {
        match self {
            Units::Metric => "kg",
            Units::Imperial => "lbs",
        }
    }

    /// Get the temperature unit label.
    pub fn temperature_unit(&self) -> &'static str {
        match self {
            Units::Metric => "°C",
            Units::Imperial => "°F",
        }
    }

    /// Convert input weight to kg for storage.
    pub fn weight_to_kg(&self, value: f64) -> f64 {
        match self {
            Units::Metric => value,
            Units::Imperial => value / Self::KG_TO_LBS,
        }
    }

    /// Convert input elevation to meters for storage.
    pub fn elevation_to_meters(&self, value: f64) -> f64 {
        match self {
            Units::Metric => value,
            Units::Imperial => value / Self::METERS_TO_FEET,
        }
    }

    /// Convert input distance to meters for storage.
    pub fn distance_to_meters(&self, value: f64, is_large: bool) -> f64 {
        match self {
            Units::Metric => {
                if is_large {
                    value * 1000.0 // km to m
                } else {
                    value // already meters
                }
            }
            Units::Imperial => {
                if is_large {
                    value / Self::KM_TO_MILES * 1000.0 // miles to m
                } else {
                    value / Self::METERS_TO_FEET // feet to m
                }
            }
        }
    }
}

/// UI theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Dark theme (default)
    #[default]
    Dark,
    /// Light theme
    Light,
}

impl std::fmt::Display for Theme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Theme::Dark => write!(f, "Dark"),
            Theme::Light => write!(f, "Light"),
        }
    }
}

// ============================================================================
// UX & Accessibility Types (Feature 008)
// ============================================================================

/// Theme selection preference with system-following option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    /// Follow system dark/light mode
    #[default]
    FollowSystem,
    /// Always use light theme
    Light,
    /// Always use dark theme
    Dark,
}

impl std::fmt::Display for ThemePreference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ThemePreference::FollowSystem => write!(f, "Follow System"),
            ThemePreference::Light => write!(f, "Light"),
            ThemePreference::Dark => write!(f, "Dark"),
        }
    }
}

/// Voice control activation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceActivation {
    /// Always listening for commands (no wake word needed)
    AlwaysOn,
    /// Requires wake word before commands ("Hey Rust Ride" or "OK Ride")
    #[default]
    WakeWord,
    /// Requires push-to-talk key
    PushToTalk,
    /// Disabled
    Off,
}

impl std::fmt::Display for VoiceActivation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VoiceActivation::AlwaysOn => write!(f, "Always On"),
            VoiceActivation::WakeWord => write!(f, "Wake Word"),
            VoiceActivation::PushToTalk => write!(f, "Push to Talk"),
            VoiceActivation::Off => write!(f, "Off"),
        }
    }
}

/// Focus indicator style options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusIndicatorStyle {
    /// Standard 2px outline
    #[default]
    Standard,
    /// Bold 4px outline for visibility
    Bold,
    /// Animated pulsing outline
    Animated,
}

/// Accessibility configuration stored per user.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessibilitySettings {
    /// Colorblind mode selection (uses ColorMode from accessibility module)
    pub color_mode: String, // "normal", "protanopia", "deuteranopia", "tritanopia"

    /// High contrast mode enabled
    pub high_contrast: bool,

    /// Screen reader optimizations enabled
    pub screen_reader_enabled: bool,

    /// Voice control enabled
    pub voice_control_enabled: bool,

    /// Voice control activation mode
    pub voice_activation: VoiceActivation,

    /// Focus indicator style
    pub focus_indicator: FocusIndicatorStyle,

    /// Reduce motion animations
    pub reduce_motion: bool,
}

impl Default for AccessibilitySettings {
    fn default() -> Self {
        Self {
            color_mode: "normal".to_string(),
            high_contrast: false,
            screen_reader_enabled: false,
            voice_control_enabled: false,
            voice_activation: VoiceActivation::WakeWord,
            focus_indicator: FocusIndicatorStyle::Standard,
            reduce_motion: false,
        }
    }
}

/// Audio feedback settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioCueSettings {
    /// Master audio enabled
    pub enabled: bool,

    /// Audio cue volume (0.0 - 1.0)
    pub volume: f32,

    /// Play sound on interval transitions
    pub interval_cues: bool,

    /// Play sound on zone changes
    pub zone_change_cues: bool,

    /// Play sound on workout start/end
    pub workout_cues: bool,

    /// Enable countdown beeps before intervals
    pub countdown_enabled: bool,

    /// Number of countdown beeps (3, 5, or 10 seconds)
    pub countdown_seconds: u8,

    /// Custom audio profile selection
    pub profile: AudioProfile,
}

impl Default for AudioCueSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 0.7,
            interval_cues: true,
            zone_change_cues: true,
            workout_cues: true,
            countdown_enabled: true,
            countdown_seconds: 3,
            profile: AudioProfile::Simple,
        }
    }
}

/// Audio profile presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioProfile {
    /// Simple beep tones
    #[default]
    Simple,
    /// Melodic tones
    Melodic,
    /// Minimal (only critical alerts)
    Minimal,
    /// Custom (user-defined frequencies)
    Custom,
}

/// Display mode for the ride screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayMode {
    /// Standard dashboard layout
    #[default]
    Normal,
    /// Large display optimized (TV Mode)
    TvMode,
    /// Minimal distraction (Flow Mode)
    FlowMode,
}

/// Flow Mode configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowModeConfig {
    /// Primary metric to display in Flow Mode
    pub primary_metric: MetricType,

    /// Show 3D world background
    pub show_world: bool,

    /// Show interval notifications
    pub show_interval_alerts: bool,

    /// Notification display duration in seconds
    pub notification_duration_secs: f32,

    /// Overlay opacity (0.0 - 1.0)
    pub overlay_opacity: f32,
}

impl Default for FlowModeConfig {
    fn default() -> Self {
        Self {
            primary_metric: MetricType::Power,
            show_world: true,
            show_interval_alerts: true,
            notification_duration_secs: 3.0,
            overlay_opacity: 0.9,
        }
    }
}

/// Date format preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateFormat {
    #[default]
    /// YYYY-MM-DD
    Iso,
    /// MM/DD/YYYY
    UsFormat,
    /// DD/MM/YYYY
    EuFormat,
}

/// Number format preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberFormat {
    #[default]
    /// 1,234.56 (comma thousands, period decimal)
    Comma,
    /// 1.234,56 (period thousands, comma decimal)
    Period,
}

/// Language and locale settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocaleSettings {
    /// Selected language code (e.g., "en-US", "es", "fr")
    pub language: String,

    /// Use system language on startup
    pub follow_system: bool,

    /// Date format preference
    pub date_format: DateFormat,

    /// Number format (decimal separator)
    pub number_format: NumberFormat,
}

impl Default for LocaleSettings {
    fn default() -> Self {
        Self {
            language: "en-US".to_string(),
            follow_system: true,
            date_format: DateFormat::Iso,
            number_format: NumberFormat::Comma,
        }
    }
}

/// Extended user preferences including all UX & Accessibility settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPreferences {
    /// Theme preference (extended from Theme to ThemePreference)
    pub theme_preference: ThemePreference,

    /// Accessibility settings
    pub accessibility: AccessibilitySettings,

    /// Audio feedback settings
    pub audio: AudioCueSettings,

    /// Current display mode
    pub display_mode: DisplayMode,

    /// Flow mode configuration
    pub flow_mode: FlowModeConfig,

    /// Locale/language settings
    pub locale: LocaleSettings,

    /// Active layout profile ID
    pub active_layout_id: Option<Uuid>,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            theme_preference: ThemePreference::FollowSystem,
            accessibility: AccessibilitySettings::default(),
            audio: AudioCueSettings::default(),
            display_mode: DisplayMode::Normal,
            flow_mode: FlowModeConfig::default(),
            locale: LocaleSettings::default(),
            active_layout_id: None,
        }
    }
}

/// User profile with physiological data and preferences.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    /// Unique identifier
    pub id: Uuid,
    /// Display name
    pub name: String,
    /// Functional Threshold Power in watts (50-600)
    pub ftp: u16,
    /// Maximum heart rate in bpm
    pub max_hr: Option<u8>,
    /// Resting heart rate in bpm
    pub resting_hr: Option<u8>,
    /// Weight in kilograms
    pub weight_kg: f32,
    /// Height in centimeters
    pub height_cm: Option<u16>,
    /// Power training zones
    #[serde(skip)]
    pub power_zones: PowerZones,
    /// Heart rate training zones
    #[serde(skip)]
    pub hr_zones: Option<HRZones>,
    /// Cadence training zones
    #[serde(skip)]
    pub cadence_zones: Option<CadenceZones>,
    /// Unit preference
    pub units: Units,
    /// Theme preference
    pub theme: Theme,
    /// Profile creation timestamp
    pub created_at: DateTime<Utc>,
    /// Last modification timestamp
    pub updated_at: DateTime<Utc>,
}

impl Default for UserProfile {
    fn default() -> Self {
        let now = Utc::now();
        let ftp = 200;

        Self {
            id: Uuid::new_v4(),
            name: "Cyclist".to_string(),
            ftp,
            max_hr: None,
            resting_hr: None,
            weight_kg: 75.0,
            height_cm: None,
            power_zones: PowerZones::from_ftp(ftp),
            hr_zones: None,
            cadence_zones: Some(CadenceZones::default()),
            units: Units::Metric,
            theme: Theme::Dark,
            created_at: now,
            updated_at: now,
        }
    }
}

impl UserProfile {
    /// Create a new user profile with the given name.
    pub fn new(name: String) -> Self {
        Self {
            name,
            ..Default::default()
        }
    }

    /// Update FTP and recalculate power zones.
    pub fn set_ftp(&mut self, ftp: u16) -> Result<(), &'static str> {
        if !Self::validate_ftp(ftp) {
            return Err("FTP must be between 50 and 600 watts");
        }

        self.ftp = ftp;
        if !self.power_zones.custom {
            self.power_zones = PowerZones::from_ftp(ftp);
        }
        self.updated_at = Utc::now();
        Ok(())
    }

    /// Update heart rate values and recalculate HR zones.
    pub fn set_heart_rate(&mut self, max_hr: Option<u8>, resting_hr: Option<u8>) {
        self.max_hr = max_hr;
        self.resting_hr = resting_hr;

        if let (Some(max), Some(rest)) = (max_hr, resting_hr) {
            if max > rest {
                self.hr_zones = Some(HRZones::from_hr(max, rest));
            }
        }
        self.updated_at = Utc::now();
    }

    /// Validate FTP value (50-600 watts).
    pub fn validate_ftp(ftp: u16) -> bool {
        (50..=600).contains(&ftp)
    }

    /// Validate weight value (30-200 kg).
    pub fn validate_weight(weight: f32) -> bool {
        (30.0..=200.0).contains(&weight)
    }

    /// Convert weight to the user's preferred units.
    pub fn display_weight(&self) -> (f32, &'static str) {
        match self.units {
            Units::Metric => (self.weight_kg, "kg"),
            Units::Imperial => (self.weight_kg * 2.20462, "lbs"),
        }
    }

    /// Convert speed to the user's preferred units.
    pub fn convert_speed(&self, speed_kmh: f32) -> (f32, &'static str) {
        match self.units {
            Units::Metric => (speed_kmh, "km/h"),
            Units::Imperial => (speed_kmh * 0.621371, "mph"),
        }
    }

    /// Convert distance to the user's preferred units.
    pub fn convert_distance(&self, distance_km: f64) -> (f64, &'static str) {
        match self.units {
            Units::Metric => (distance_km, "km"),
            Units::Imperial => (distance_km * 0.621371, "mi"),
        }
    }
}

/// Application configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// Application version
    pub version: String,
    /// Data directory path
    #[serde(skip)]
    pub data_dir: PathBuf,
    /// Sensor settings
    pub sensors: SensorSettings,
    /// Recording settings
    pub recording: RecordingSettings,
    /// UI settings
    pub ui: UiSettings,
    /// Audio and TTS settings
    #[serde(default)]
    pub audio: AudioConfig,
    /// T064: Daemon settings for headless operation
    #[serde(default)]
    pub daemon: DaemonSettings,
    /// T008: Mobile companion app server settings
    #[serde(default)]
    pub companion: CompanionConfig,
    /// T012: MQTT smart fan control settings
    #[serde(default)]
    pub mqtt: MqttConfig,
    /// Extended user preferences (theme, accessibility, voice control)
    #[serde(default)]
    pub preferences: UserPreferences,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            data_dir: PathBuf::new(),
            sensors: SensorSettings::default(),
            recording: RecordingSettings::default(),
            ui: UiSettings::default(),
            audio: AudioConfig::default(),
            daemon: DaemonSettings::default(),
            companion: CompanionConfig::default(),
            mqtt: MqttConfig::default(),
            preferences: UserPreferences::default(),
        }
    }
}

/// Sensor-related settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensorSettings {
    /// Auto-reconnect on disconnect
    pub auto_reconnect: bool,
    /// Discovery timeout in seconds
    pub discovery_timeout_secs: u32,
    /// Connection timeout in seconds
    pub connection_timeout_secs: u32,
}

impl Default for SensorSettings {
    fn default() -> Self {
        Self {
            auto_reconnect: true,
            discovery_timeout_secs: 30,
            connection_timeout_secs: 10,
        }
    }
}

/// Recording-related settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordingSettings {
    /// Auto-save interval in seconds
    pub autosave_interval_secs: u32,
    /// Maximum power filter (values above this are noise)
    pub max_power_filter: u16,
    /// Record zero-power samples
    pub record_zeros: bool,
}

impl Default for RecordingSettings {
    fn default() -> Self {
        Self {
            autosave_interval_secs: 30,
            max_power_filter: 2000,
            record_zeros: true,
        }
    }
}

/// Metric types that can be displayed on the dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricType {
    /// Instantaneous power
    Power,
    /// 3-second power average
    Power3s,
    /// Heart rate
    HeartRate,
    /// Cadence
    Cadence,
    /// 3-second cadence average
    Cadence3s,
    /// 10-second cadence average
    Cadence10s,
    /// Speed
    Speed,
    /// Distance
    Distance,
    /// Elapsed time
    Duration,
    /// Calories
    Calories,
    /// Normalized power
    NormalizedPower,
    /// Training Stress Score
    Tss,
    /// Intensity Factor
    IntensityFactor,
    /// Current power zone
    PowerZone,
    /// Current HR zone
    HrZone,
    /// Current cadence zone
    CadenceZone,
}

impl std::fmt::Display for MetricType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MetricType::Power => write!(f, "Power"),
            MetricType::Power3s => write!(f, "3s Power"),
            MetricType::HeartRate => write!(f, "Heart Rate"),
            MetricType::Cadence => write!(f, "Cadence"),
            MetricType::Cadence3s => write!(f, "3s Cadence"),
            MetricType::Cadence10s => write!(f, "10s Cadence"),
            MetricType::Speed => write!(f, "Speed"),
            MetricType::Distance => write!(f, "Distance"),
            MetricType::Duration => write!(f, "Duration"),
            MetricType::Calories => write!(f, "Calories"),
            MetricType::NormalizedPower => write!(f, "NP"),
            MetricType::Tss => write!(f, "TSS"),
            MetricType::IntensityFactor => write!(f, "IF"),
            MetricType::PowerZone => write!(f, "Power Zone"),
            MetricType::HrZone => write!(f, "HR Zone"),
            MetricType::CadenceZone => write!(f, "Cadence Zone"),
        }
    }
}

/// Dashboard layout configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardLayout {
    /// Primary metrics (shown large, in order)
    pub primary_metrics: Vec<MetricType>,
    /// Secondary metrics (shown medium, in order)
    pub secondary_metrics: Vec<MetricType>,
    /// Tertiary metrics (shown small, in order)
    pub tertiary_metrics: Vec<MetricType>,
}

impl Default for DashboardLayout {
    fn default() -> Self {
        Self {
            primary_metrics: vec![
                MetricType::Power,
                MetricType::HeartRate,
                MetricType::Cadence,
            ],
            secondary_metrics: vec![
                MetricType::Duration,
                MetricType::Distance,
                MetricType::Speed,
                MetricType::Power3s,
                MetricType::Calories,
            ],
            tertiary_metrics: vec![
                MetricType::NormalizedPower,
                MetricType::Tss,
                MetricType::IntensityFactor,
            ],
        }
    }
}

/// UI-related settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiSettings {
    /// Show 3-second average power
    pub show_3s_power: bool,
    /// Show normalized power during ride
    pub show_normalized_power: bool,
    /// Show zone colors
    pub show_zone_colors: bool,
    /// Font scale multiplier
    pub font_scale: f32,
    /// Dashboard metric layout
    #[serde(default)]
    pub dashboard_layout: DashboardLayout,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            show_3s_power: true,
            show_normalized_power: true,
            show_zone_colors: true,
            font_scale: 1.0,
            dashboard_layout: DashboardLayout::default(),
        }
    }
}

/// Get the application data directory.
pub fn get_data_dir() -> PathBuf {
    directories::ProjectDirs::from("com", "rustride", "RustRide")
        .map(|dirs| dirs.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Get the configuration file path.
pub fn get_config_path() -> PathBuf {
    get_data_dir().join("config.toml")
}

/// Load application configuration from file.
pub fn load_config() -> Result<AppConfig, ConfigError> {
    let path = get_config_path();

    if !path.exists() {
        let config = AppConfig {
            data_dir: get_data_dir(),
            ..Default::default()
        };
        return Ok(config);
    }

    let content =
        std::fs::read_to_string(&path).map_err(|e| ConfigError::IoError(e.to_string()))?;

    let mut config: AppConfig =
        toml::from_str(&content).map_err(|e| ConfigError::ParseError(e.to_string()))?;

    config.data_dir = get_data_dir();

    Ok(config)
}

/// Save application configuration to file.
pub fn save_config(config: &AppConfig) -> Result<(), ConfigError> {
    let path = get_config_path();

    // Ensure parent directory exists
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| ConfigError::IoError(e.to_string()))?;
    }

    let content =
        toml::to_string_pretty(config).map_err(|e| ConfigError::SerializeError(e.to_string()))?;

    std::fs::write(&path, content).map_err(|e| ConfigError::IoError(e.to_string()))?;

    Ok(())
}

/// Configuration errors.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("IO error: {0}")]
    IoError(String),

    #[error("Parse error: {0}")]
    ParseError(String),

    #[error("Serialize error: {0}")]
    SerializeError(String),
}

// =============================================================================
// T064-T070: Daemon Configuration (Feature 009 - Headless/CLI Mode)
// =============================================================================

/// Log level options for daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Error level only
    Error,
    /// Warnings and errors
    Warn,
    /// Informational messages (default)
    #[default]
    Info,
    /// Debug messages
    Debug,
    /// Trace messages (verbose)
    Trace,
}

impl std::fmt::Display for LogLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LogLevel::Error => write!(f, "error"),
            LogLevel::Warn => write!(f, "warn"),
            LogLevel::Info => write!(f, "info"),
            LogLevel::Debug => write!(f, "debug"),
            LogLevel::Trace => write!(f, "trace"),
        }
    }
}

/// Preferred sensor entry for auto-connection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreferredSensor {
    /// Sensor ID (BLE address or identifier)
    pub id: String,
    /// Friendly name for the sensor
    pub name: String,
    /// Sensor type for matching
    pub sensor_type: String,
}

/// T064-T070: Daemon-specific settings for headless operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonSettings {
    /// T069: Custom socket path (default: /run/user/{uid}/rustride.sock)
    #[serde(default)]
    pub socket_path: Option<PathBuf>,

    /// T067: Custom log file path (default: none, logs to stderr)
    #[serde(default)]
    pub log_path: Option<PathBuf>,

    /// T067: Log level for daemon (default: info)
    #[serde(default)]
    pub log_level: LogLevel,

    /// T065: List of preferred sensors to auto-connect on startup
    #[serde(default)]
    pub preferred_sensors: Vec<PreferredSensor>,

    /// Auto-save interval in seconds (default: 30)
    #[serde(default = "default_autosave_interval")]
    pub autosave_interval_secs: u32,

    /// Enable crash recovery detection
    #[serde(default = "default_true")]
    pub enable_crash_recovery: bool,

    /// PID file path (default: /run/user/{uid}/rustride.pid)
    #[serde(default)]
    pub pid_path: Option<PathBuf>,
}

fn default_autosave_interval() -> u32 {
    30
}

fn default_true() -> bool {
    true
}

impl Default for DaemonSettings {
    fn default() -> Self {
        Self {
            socket_path: None,
            log_path: None,
            log_level: LogLevel::Info,
            preferred_sensors: Vec::new(),
            autosave_interval_secs: 30,
            enable_crash_recovery: true,
            pid_path: None,
        }
    }
}

impl DaemonSettings {
    /// T070: Validate settings and apply safe defaults on error.
    pub fn validate(&mut self) {
        // Ensure autosave interval is reasonable (5-300 seconds)
        if self.autosave_interval_secs < 5 {
            tracing::warn!(
                "Autosave interval {} too low, using 5 seconds",
                self.autosave_interval_secs
            );
            self.autosave_interval_secs = 5;
        } else if self.autosave_interval_secs > 300 {
            tracing::warn!(
                "Autosave interval {} too high, using 300 seconds",
                self.autosave_interval_secs
            );
            self.autosave_interval_secs = 300;
        }

        // Validate socket path if provided
        if let Some(ref path) = self.socket_path {
            if let Some(parent) = path.parent() {
                if !parent.exists() {
                    tracing::warn!("Socket path parent directory does not exist: {:?}", parent);
                }
            }
        }

        // Validate log path if provided
        if let Some(ref path) = self.log_path {
            if let Some(parent) = path.parent() {
                if !parent.exists() {
                    tracing::warn!("Log path parent directory does not exist: {:?}", parent);
                }
            }
        }
    }

    /// Get the effective socket path.
    pub fn get_socket_path(&self) -> PathBuf {
        self.socket_path.clone().unwrap_or_else(default_socket_path)
    }

    /// Get the effective PID path.
    pub fn get_pid_path(&self) -> PathBuf {
        self.pid_path.clone().unwrap_or_else(default_pid_path)
    }
}

/// Get the default socket path for the daemon.
#[cfg(target_os = "linux")]
pub fn default_socket_path() -> PathBuf {
    // Use XDG_RUNTIME_DIR if available, otherwise /tmp
    std::env::var("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/tmp"))
        .join("rustride.sock")
}

#[cfg(not(target_os = "linux"))]
pub fn default_socket_path() -> PathBuf {
    // Not used on non-Linux, but provide a default
    PathBuf::from("/tmp/rustride.sock")
}

/// Get the default PID path for the daemon.
#[cfg(target_os = "linux")]
pub fn default_pid_path() -> PathBuf {
    std::env::var("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/tmp"))
        .join("rustride.pid")
}

#[cfg(not(target_os = "linux"))]
pub fn default_pid_path() -> PathBuf {
    PathBuf::from("/tmp/rustride.pid")
}

/// Load daemon configuration from TOML file.
pub fn load_daemon_config() -> DaemonSettings {
    let config = load_config().unwrap_or_default();
    config.daemon
}

/// Example TOML configuration for daemon settings.
/// This can be used to generate a default config file.
pub fn example_daemon_config() -> &'static str {
    r#"
# Daemon settings for headless operation
[daemon]
# Custom socket path (optional)
# socket_path = "/run/rustride/rustride.sock"

# Custom log file path (optional, default logs to stderr)
# log_path = "/var/log/rustride/daemon.log"

# Log level: error, warn, info, debug, trace
log_level = "info"

# Autosave interval in seconds (5-300)
autosave_interval_secs = 30

# Enable crash recovery detection
enable_crash_recovery = true

# Preferred sensors for auto-connection on startup
# [[daemon.preferred_sensors]]
# id = "12:34:56:78:9A:BC"
# name = "My Trainer"
# sensor_type = "smart_trainer"
"#
}

/// Example TOML configuration for audio/TTS settings.
/// This can be used to generate a default config file.
pub fn example_audio_config() -> &'static str {
    r#"
# Audio and TTS settings
[audio]
# Master enable for all audio
enabled = true

# Master volume (0-100)
volume = 80

# Enable voice/TTS
voice_enabled = true

# Voice volume (0-100)
voice_volume = 100

# Preferred voice name (OS-dependent, use null for system default)
# preferred_voice = "Microsoft David Desktop"

# Speech rate multiplier (0.5 - 2.0, where 1.0 is normal)
speech_rate = 1.0

# Enable sound effects
sound_effects_enabled = true

# Sound effects volume (0-100)
sound_effects_volume = 80

# Minimum interval between alerts in milliseconds (prevents spam)
min_alert_interval_ms = 3000
"#
}

/// Load audio configuration from the config file.
/// Returns default AudioConfig if config file doesn't exist or is invalid.
pub fn load_audio_config() -> AudioConfig {
    let config = load_config().unwrap_or_default();
    config.audio
}

/// Example TOML configuration for companion server settings.
/// This can be used to generate a default config file.
pub fn example_companion_config() -> &'static str {
    r#"
# Mobile companion app server settings
[companion]
# Enable the companion server for mobile app connectivity
enabled = false

# Port to listen on for WebSocket connections (default: 9876)
port = 9876

# Require PIN authentication for mobile connections
require_pin = true

# Session timeout in seconds (0 = no timeout, default: 3600 = 1 hour)
session_timeout_secs = 3600

# Maximum number of concurrent mobile connections (default: 5)
max_connections = 5
"#
}

/// Load companion server configuration from the config file.
/// Returns default CompanionConfig if config file doesn't exist or is invalid.
pub fn load_companion_config() -> CompanionConfig {
    let config = load_config().unwrap_or_default();
    config.companion
}

/// Example TOML configuration for MQTT smart fan settings.
/// This can be used to generate a default config file.
pub fn example_mqtt_config() -> &'static str {
    r#"
# MQTT smart fan control settings
[mqtt]
# Enable MQTT for smart fan control
enabled = false

# MQTT broker hostname or IP address
broker_host = "localhost"

# MQTT broker port (default: 1883 for plain, 8883 for TLS)
broker_port = 1883

# Use TLS/SSL for secure connection
use_tls = false

# Username for broker authentication (optional)
# username = "homeassistant"

# Password is stored securely in the OS keyring, not in this file

# Unique client ID for this connection (auto-generated if not specified)
# client_id = "rustride-fan-control"

# Reconnect interval in seconds when connection is lost
reconnect_interval_secs = 5

# Keep-alive interval in seconds
keep_alive_secs = 60

# Connection timeout in seconds
connection_timeout_secs = 30

# Maximum reconnection attempts (null = unlimited)
# max_reconnect_attempts = 10
"#
}

/// Load MQTT configuration from the config file.
/// Returns default MqttConfig if config file doesn't exist or is invalid.
pub fn load_mqtt_config() -> MqttConfig {
    let config = load_config().unwrap_or_default();
    config.mqtt
}

// =============================================================================
// Voice Control Configuration (Feature 018)
// =============================================================================

/// Voice control settings extracted from accessibility settings.
///
/// This provides a focused view of voice control configuration for the voice engine.
#[derive(Debug, Clone)]
pub struct VoiceControlSettings {
    /// Whether voice control is enabled.
    pub enabled: bool,
    /// Voice activation mode (always-on, wake word, push-to-talk, off).
    pub activation: VoiceActivation,
}

impl Default for VoiceControlSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            activation: VoiceActivation::WakeWord,
        }
    }
}

impl VoiceControlSettings {
    /// Create new voice control settings.
    pub fn new(enabled: bool, activation: VoiceActivation) -> Self {
        Self {
            enabled,
            activation,
        }
    }

    /// Check if voice control is active (enabled and not Off).
    pub fn is_active(&self) -> bool {
        self.enabled && self.activation != VoiceActivation::Off
    }

    /// Create from accessibility settings.
    pub fn from_accessibility(settings: &AccessibilitySettings) -> Self {
        Self {
            enabled: settings.voice_control_enabled,
            activation: settings.voice_activation,
        }
    }
}

/// Load voice control settings from the stored user preferences.
///
/// This reads from the user profile database if available, falling back to defaults.
pub fn load_voice_control_settings() -> VoiceControlSettings {
    // Try to load from the config/preferences
    // For now, return defaults - the actual preferences are loaded from the database
    // via the profile system. This function serves as a convenience accessor.
    VoiceControlSettings::default()
}

/// Example TOML configuration for voice control settings.
/// This can be used to generate a default config file.
pub fn example_voice_control_config() -> &'static str {
    r#"
# Voice control settings (in accessibility section of user preferences)
# These are stored per-user in the profile database, not in config.toml.
#
# voice_control_enabled = false
# voice_activation = "wake_word"  # always_on, wake_word, push_to_talk, off
#
# Note: Voice control requires the vosk-model to be downloaded.
# The model is stored at:
#   Windows: %APPDATA%\RustRide\vosk-model
#   macOS: ~/Library/Application Support/RustRide/vosk-model
#   Linux: ~/.local/share/RustRide/vosk-model
"#
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_config_default_has_audio() {
        let config = AppConfig::default();
        // Verify audio config is included with defaults
        assert!(config.audio.enabled);
        assert_eq!(config.audio.volume, 80);
        assert!(config.audio.voice_enabled);
        assert_eq!(config.audio.voice_volume, 100);
        assert!(config.audio.preferred_voice.is_none());
        assert!((config.audio.speech_rate - 1.0).abs() < f32::EPSILON);
        assert!(config.audio.sound_effects_enabled);
        assert_eq!(config.audio.sound_effects_volume, 80);
        assert_eq!(config.audio.min_alert_interval_ms, 3000);
    }

    #[test]
    fn test_audio_config_serialization() {
        let mut audio = AudioConfig::default();
        audio.preferred_voice = Some("Test Voice".to_string());
        audio.speech_rate = 1.5;
        audio.voice_volume = 75;

        let config = AppConfig {
            audio,
            ..Default::default()
        };

        // Serialize to TOML
        let toml_str = toml::to_string(&config).expect("Failed to serialize");

        // Verify the audio section is present
        assert!(toml_str.contains("[audio]"));
        assert!(toml_str.contains("preferred_voice = \"Test Voice\""));
        assert!(toml_str.contains("speech_rate = 1.5"));
        assert!(toml_str.contains("voice_volume = 75"));
    }

    #[test]
    fn test_audio_config_deserialization() {
        let toml_str = r#"
            version = "0.1.0"

            [sensors]
            auto_reconnect = true
            discovery_timeout_secs = 30
            connection_timeout_secs = 10

            [recording]
            autosave_interval_secs = 30
            max_power_filter = 2000
            record_zeros = true

            [ui]
            show_3s_power = true
            show_normalized_power = true
            show_zone_colors = true
            font_scale = 1.0

            [audio]
            enabled = true
            volume = 90
            voice_enabled = true
            voice_volume = 85
            preferred_voice = "Custom Voice"
            speech_rate = 1.2
            sound_effects_enabled = false
            sound_effects_volume = 70
            min_alert_interval_ms = 2000
        "#;

        let config: AppConfig = toml::from_str(toml_str).expect("Failed to deserialize");

        assert!(config.audio.enabled);
        assert_eq!(config.audio.volume, 90);
        assert!(config.audio.voice_enabled);
        assert_eq!(config.audio.voice_volume, 85);
        assert_eq!(
            config.audio.preferred_voice,
            Some("Custom Voice".to_string())
        );
        assert!((config.audio.speech_rate - 1.2).abs() < f32::EPSILON);
        assert!(!config.audio.sound_effects_enabled);
        assert_eq!(config.audio.sound_effects_volume, 70);
        assert_eq!(config.audio.min_alert_interval_ms, 2000);
    }

    #[test]
    fn test_audio_config_missing_uses_defaults() {
        // Config without audio section should use defaults
        let toml_str = r#"
            version = "0.1.0"

            [sensors]
            auto_reconnect = true
            discovery_timeout_secs = 30
            connection_timeout_secs = 10

            [recording]
            autosave_interval_secs = 30
            max_power_filter = 2000
            record_zeros = true

            [ui]
            show_3s_power = true
            show_normalized_power = true
            show_zone_colors = true
            font_scale = 1.0
        "#;

        let config: AppConfig = toml::from_str(toml_str).expect("Failed to deserialize");

        // Should have default audio settings
        assert!(config.audio.enabled);
        assert_eq!(config.audio.volume, 80);
        assert!(config.audio.voice_enabled);
        assert_eq!(config.audio.voice_volume, 100);
        assert!(config.audio.preferred_voice.is_none());
        assert!((config.audio.speech_rate - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn test_audio_config_partial_uses_defaults() {
        // Config with partial audio section should use defaults for missing fields
        let toml_str = r#"
            version = "0.1.0"

            [sensors]
            auto_reconnect = true
            discovery_timeout_secs = 30
            connection_timeout_secs = 10

            [recording]
            autosave_interval_secs = 30
            max_power_filter = 2000
            record_zeros = true

            [ui]
            show_3s_power = true
            show_normalized_power = true
            show_zone_colors = true
            font_scale = 1.0

            [audio]
            speech_rate = 1.5
            preferred_voice = "My Voice"
        "#;

        let config: AppConfig = toml::from_str(toml_str).expect("Failed to deserialize");

        // Custom values should be preserved
        assert!((config.audio.speech_rate - 1.5).abs() < f32::EPSILON);
        assert_eq!(config.audio.preferred_voice, Some("My Voice".to_string()));

        // Other fields should use defaults
        assert!(config.audio.enabled);
        assert_eq!(config.audio.volume, 80);
        assert!(config.audio.voice_enabled);
        assert_eq!(config.audio.voice_volume, 100);
    }

    // =========================================================================
    // T008: CompanionConfig Tests
    // =========================================================================

    #[test]
    fn test_app_config_default_has_companion() {
        let config = AppConfig::default();
        // Verify companion config is included with defaults
        assert!(!config.companion.enabled);
        assert_eq!(config.companion.port, 9876);
        assert!(config.companion.require_pin);
        assert_eq!(config.companion.session_timeout_secs, 3600);
        assert_eq!(config.companion.max_connections, 5);
    }

    #[test]
    fn test_companion_config_serialization() {
        let companion = CompanionConfig {
            enabled: true,
            port: 8080,
            require_pin: false,
            session_timeout_secs: 7200,
            max_connections: 10,
        };

        let config = AppConfig {
            companion,
            ..Default::default()
        };

        // Serialize to TOML
        let toml_str = toml::to_string(&config).expect("Failed to serialize");

        // Verify the companion section is present
        assert!(toml_str.contains("[companion]"));
        assert!(toml_str.contains("enabled = true"));
        assert!(toml_str.contains("port = 8080"));
        assert!(toml_str.contains("require_pin = false"));
        assert!(toml_str.contains("session_timeout_secs = 7200"));
        assert!(toml_str.contains("max_connections = 10"));
    }

    #[test]
    fn test_companion_config_deserialization() {
        let toml_str = r#"
            version = "0.1.0"

            [sensors]
            auto_reconnect = true
            discovery_timeout_secs = 30
            connection_timeout_secs = 10

            [recording]
            autosave_interval_secs = 30
            max_power_filter = 2000
            record_zeros = true

            [ui]
            show_3s_power = true
            show_normalized_power = true
            show_zone_colors = true
            font_scale = 1.0

            [companion]
            enabled = true
            port = 9999
            require_pin = false
            session_timeout_secs = 1800
            max_connections = 3
        "#;

        let config: AppConfig = toml::from_str(toml_str).expect("Failed to deserialize");

        assert!(config.companion.enabled);
        assert_eq!(config.companion.port, 9999);
        assert!(!config.companion.require_pin);
        assert_eq!(config.companion.session_timeout_secs, 1800);
        assert_eq!(config.companion.max_connections, 3);
    }

    #[test]
    fn test_companion_config_missing_uses_defaults() {
        // Config without companion section should use defaults
        let toml_str = r#"
            version = "0.1.0"

            [sensors]
            auto_reconnect = true
            discovery_timeout_secs = 30
            connection_timeout_secs = 10

            [recording]
            autosave_interval_secs = 30
            max_power_filter = 2000
            record_zeros = true

            [ui]
            show_3s_power = true
            show_normalized_power = true
            show_zone_colors = true
            font_scale = 1.0
        "#;

        let config: AppConfig = toml::from_str(toml_str).expect("Failed to deserialize");

        // Should have default companion settings
        assert!(!config.companion.enabled);
        assert_eq!(config.companion.port, 9876);
        assert!(config.companion.require_pin);
        assert_eq!(config.companion.session_timeout_secs, 3600);
        assert_eq!(config.companion.max_connections, 5);
    }

    #[test]
    fn test_companion_config_partial_uses_defaults() {
        // Config with partial companion section should use defaults for missing fields
        let toml_str = r#"
            version = "0.1.0"

            [sensors]
            auto_reconnect = true
            discovery_timeout_secs = 30
            connection_timeout_secs = 10

            [recording]
            autosave_interval_secs = 30
            max_power_filter = 2000
            record_zeros = true

            [ui]
            show_3s_power = true
            show_normalized_power = true
            show_zone_colors = true
            font_scale = 1.0

            [companion]
            enabled = true
            port = 5555
        "#;

        let config: AppConfig = toml::from_str(toml_str).expect("Failed to deserialize");

        // Custom values should be preserved
        assert!(config.companion.enabled);
        assert_eq!(config.companion.port, 5555);

        // Other fields should use defaults
        assert!(config.companion.require_pin);
        assert_eq!(config.companion.session_timeout_secs, 3600);
        assert_eq!(config.companion.max_connections, 5);
    }

    // =========================================================================
    // T012: MqttConfig Tests
    // =========================================================================

    #[test]
    fn test_app_config_default_has_mqtt() {
        let config = AppConfig::default();
        // Verify mqtt config is included with defaults
        assert!(!config.mqtt.enabled);
        assert_eq!(config.mqtt.broker_host, "localhost");
        assert_eq!(config.mqtt.broker_port, 1883);
        assert!(!config.mqtt.use_tls);
        assert!(config.mqtt.username.is_none());
        assert_eq!(config.mqtt.reconnect_interval_secs, 5);
        assert_eq!(config.mqtt.keep_alive_secs, 60);
        assert_eq!(config.mqtt.connection_timeout_secs, 30);
        assert!(config.mqtt.max_reconnect_attempts.is_none());
    }

    #[test]
    fn test_mqtt_config_serialization() {
        let mqtt = MqttConfig {
            enabled: true,
            broker_host: "mqtt.example.com".to_string(),
            broker_port: 8883,
            use_tls: true,
            username: Some("testuser".to_string()),
            client_id: "rustride-test".to_string(),
            reconnect_interval_secs: 10,
            keep_alive_secs: 120,
            connection_timeout_secs: 60,
            max_reconnect_attempts: Some(5),
        };

        let config = AppConfig {
            mqtt,
            ..Default::default()
        };

        // Serialize to TOML
        let toml_str = toml::to_string(&config).expect("Failed to serialize");

        // Verify the mqtt section is present
        assert!(toml_str.contains("[mqtt]"));
        assert!(toml_str.contains("enabled = true"));
        assert!(toml_str.contains("broker_host = \"mqtt.example.com\""));
        assert!(toml_str.contains("broker_port = 8883"));
        assert!(toml_str.contains("use_tls = true"));
        assert!(toml_str.contains("username = \"testuser\""));
        assert!(toml_str.contains("client_id = \"rustride-test\""));
        assert!(toml_str.contains("max_reconnect_attempts = 5"));
    }

    #[test]
    fn test_mqtt_config_deserialization() {
        let toml_str = r#"
            version = "0.1.0"

            [sensors]
            auto_reconnect = true
            discovery_timeout_secs = 30
            connection_timeout_secs = 10

            [recording]
            autosave_interval_secs = 30
            max_power_filter = 2000
            record_zeros = true

            [ui]
            show_3s_power = true
            show_normalized_power = true
            show_zone_colors = true
            font_scale = 1.0

            [mqtt]
            enabled = true
            broker_host = "192.168.1.100"
            broker_port = 1883
            use_tls = false
            username = "homeassistant"
            client_id = "rustride-fan"
            reconnect_interval_secs = 3
            keep_alive_secs = 30
            connection_timeout_secs = 15
            max_reconnect_attempts = 10
        "#;

        let config: AppConfig = toml::from_str(toml_str).expect("Failed to deserialize");

        assert!(config.mqtt.enabled);
        assert_eq!(config.mqtt.broker_host, "192.168.1.100");
        assert_eq!(config.mqtt.broker_port, 1883);
        assert!(!config.mqtt.use_tls);
        assert_eq!(config.mqtt.username, Some("homeassistant".to_string()));
        assert_eq!(config.mqtt.client_id, "rustride-fan");
        assert_eq!(config.mqtt.reconnect_interval_secs, 3);
        assert_eq!(config.mqtt.keep_alive_secs, 30);
        assert_eq!(config.mqtt.connection_timeout_secs, 15);
        assert_eq!(config.mqtt.max_reconnect_attempts, Some(10));
    }

    #[test]
    fn test_mqtt_config_missing_uses_defaults() {
        // Config without mqtt section should use defaults
        let toml_str = r#"
            version = "0.1.0"

            [sensors]
            auto_reconnect = true
            discovery_timeout_secs = 30
            connection_timeout_secs = 10

            [recording]
            autosave_interval_secs = 30
            max_power_filter = 2000
            record_zeros = true

            [ui]
            show_3s_power = true
            show_normalized_power = true
            show_zone_colors = true
            font_scale = 1.0
        "#;

        let config: AppConfig = toml::from_str(toml_str).expect("Failed to deserialize");

        // Should have default mqtt settings
        assert!(!config.mqtt.enabled);
        assert_eq!(config.mqtt.broker_host, "localhost");
        assert_eq!(config.mqtt.broker_port, 1883);
        assert!(!config.mqtt.use_tls);
        assert!(config.mqtt.username.is_none());
        assert_eq!(config.mqtt.reconnect_interval_secs, 5);
        assert_eq!(config.mqtt.keep_alive_secs, 60);
        assert_eq!(config.mqtt.connection_timeout_secs, 30);
        assert!(config.mqtt.max_reconnect_attempts.is_none());
    }

    #[test]
    fn test_mqtt_config_partial_uses_defaults() {
        // Config with partial mqtt section should use defaults for missing fields
        let toml_str = r#"
            version = "0.1.0"

            [sensors]
            auto_reconnect = true
            discovery_timeout_secs = 30
            connection_timeout_secs = 10

            [recording]
            autosave_interval_secs = 30
            max_power_filter = 2000
            record_zeros = true

            [ui]
            show_3s_power = true
            show_normalized_power = true
            show_zone_colors = true
            font_scale = 1.0

            [mqtt]
            enabled = true
            broker_host = "homeassistant.local"
            broker_port = 1883
        "#;

        let config: AppConfig = toml::from_str(toml_str).expect("Failed to deserialize");

        // Custom values should be preserved
        assert!(config.mqtt.enabled);
        assert_eq!(config.mqtt.broker_host, "homeassistant.local");
        assert_eq!(config.mqtt.broker_port, 1883);

        // Other fields should use defaults
        assert!(!config.mqtt.use_tls);
        assert!(config.mqtt.username.is_none());
        assert_eq!(config.mqtt.reconnect_interval_secs, 5);
        assert_eq!(config.mqtt.keep_alive_secs, 60);
        assert_eq!(config.mqtt.connection_timeout_secs, 30);
        assert!(config.mqtt.max_reconnect_attempts.is_none());
    }

    // =========================================================================
    // Voice Control Settings Tests (Feature 018)
    // =========================================================================

    #[test]
    fn test_voice_activation_display() {
        assert_eq!(VoiceActivation::AlwaysOn.to_string(), "Always On");
        assert_eq!(VoiceActivation::WakeWord.to_string(), "Wake Word");
        assert_eq!(VoiceActivation::PushToTalk.to_string(), "Push to Talk");
        assert_eq!(VoiceActivation::Off.to_string(), "Off");
    }

    #[test]
    fn test_voice_activation_default() {
        assert_eq!(VoiceActivation::default(), VoiceActivation::WakeWord);
    }

    #[test]
    fn test_voice_control_settings_default() {
        let settings = VoiceControlSettings::default();
        assert!(!settings.enabled);
        assert_eq!(settings.activation, VoiceActivation::WakeWord);
        assert!(!settings.is_active());
    }

    #[test]
    fn test_voice_control_settings_new() {
        let settings = VoiceControlSettings::new(true, VoiceActivation::PushToTalk);
        assert!(settings.enabled);
        assert_eq!(settings.activation, VoiceActivation::PushToTalk);
    }

    #[test]
    fn test_voice_control_settings_is_active() {
        // Enabled + AlwaysOn = active
        let settings = VoiceControlSettings::new(true, VoiceActivation::AlwaysOn);
        assert!(settings.is_active());

        // Enabled + WakeWord = active
        let settings = VoiceControlSettings::new(true, VoiceActivation::WakeWord);
        assert!(settings.is_active());

        // Enabled + PushToTalk = active
        let settings = VoiceControlSettings::new(true, VoiceActivation::PushToTalk);
        assert!(settings.is_active());

        // Enabled + Off = not active
        let settings = VoiceControlSettings::new(true, VoiceActivation::Off);
        assert!(!settings.is_active());

        // Disabled + any mode = not active
        let settings = VoiceControlSettings::new(false, VoiceActivation::AlwaysOn);
        assert!(!settings.is_active());
    }

    #[test]
    fn test_voice_control_settings_from_accessibility() {
        let accessibility = AccessibilitySettings {
            voice_control_enabled: true,
            voice_activation: VoiceActivation::PushToTalk,
            ..Default::default()
        };

        let settings = VoiceControlSettings::from_accessibility(&accessibility);
        assert!(settings.enabled);
        assert_eq!(settings.activation, VoiceActivation::PushToTalk);
        assert!(settings.is_active());
    }

    #[test]
    fn test_accessibility_settings_default_voice() {
        let settings = AccessibilitySettings::default();
        assert!(!settings.voice_control_enabled);
        assert_eq!(settings.voice_activation, VoiceActivation::WakeWord);
    }

    #[test]
    fn test_voice_activation_serialization() {
        // Test that VoiceActivation serializes correctly
        let settings = AccessibilitySettings {
            voice_control_enabled: true,
            voice_activation: VoiceActivation::PushToTalk,
            ..Default::default()
        };

        // Serialize
        let serialized = toml::to_string(&settings).expect("Failed to serialize");
        assert!(serialized.contains("voice_activation = \"push_to_talk\""));

        // Test all variants
        let settings = AccessibilitySettings {
            voice_activation: VoiceActivation::AlwaysOn,
            ..Default::default()
        };
        let serialized = toml::to_string(&settings).expect("Failed to serialize");
        assert!(serialized.contains("voice_activation = \"always_on\""));

        let settings = AccessibilitySettings {
            voice_activation: VoiceActivation::WakeWord,
            ..Default::default()
        };
        let serialized = toml::to_string(&settings).expect("Failed to serialize");
        assert!(serialized.contains("voice_activation = \"wake_word\""));

        let settings = AccessibilitySettings {
            voice_activation: VoiceActivation::Off,
            ..Default::default()
        };
        let serialized = toml::to_string(&settings).expect("Failed to serialize");
        assert!(serialized.contains("voice_activation = \"off\""));
    }

    #[test]
    fn test_voice_activation_deserialization() {
        let toml_str = r#"
            color_mode = "normal"
            high_contrast = false
            screen_reader_enabled = false
            voice_control_enabled = true
            voice_activation = "push_to_talk"
            focus_indicator = "standard"
            reduce_motion = false
        "#;

        let settings: AccessibilitySettings =
            toml::from_str(toml_str).expect("Failed to deserialize");
        assert!(settings.voice_control_enabled);
        assert_eq!(settings.voice_activation, VoiceActivation::PushToTalk);
    }
}
