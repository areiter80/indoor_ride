//! User profile and application configuration.
//!
//! T010: Implement Config loading from TOML
//! T016: Define UserProfile struct with FTP, zones, preferences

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
    /// Follow the computer's light or dark appearance
    System,
}

impl std::fmt::Display for Theme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Theme::Dark => write!(f, "Dark"),
            Theme::Light => write!(f, "Light"),
            Theme::System => write!(f, "Match the system"),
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
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            data_dir: PathBuf::new(),
            sensors: SensorSettings::default(),
            recording: RecordingSettings::default(),
            ui: UiSettings::default(),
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
