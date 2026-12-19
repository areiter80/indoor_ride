//! Settings screen implementation.
//!
//! T120: Create settings screen with profile section
//! T121: Implement FTP, max HR, resting HR, weight, height inputs
//! T122: Implement power zone editor with auto-calculate toggle
//! T123: Implement HR zone editor
//! T124: Implement unit preference toggle (metric/imperial)
//! T125: Implement theme toggle (dark/light)
//! T076: Display current FTP with confidence on profile screen
//! T124: Add rider type display to profile screen
//! T146: Add immersion effect toggles to settings
//! T064: Add audio alert settings to settings screen
//! T092: Add HID device list and button mapping UI with learning mode

use egui::{Align, Color32, Layout, RichText, ScrollArea, Ui};
use std::collections::HashMap;

use crate::audio::{AlertCategory, AlertType, AudioConfig, VoiceInfo};
use crate::hid::{
    get_default_mappings, ButtonAction, HidConfig, HidDevice, HidDeviceConfig, HidDeviceStatus,
};
use crate::integrations::mqtt::{FanProfile, MqttConfig, MqttCredentialStore, PayloadFormat};
use crate::ui::settings::{
    AudioSettingsAction, AudioSettingsPanel, AudioSettingsPanelConfig, AudioTestType,
};

use crate::integrations::sync::{SyncConfig, SyncPlatform};
use crate::integrations::weather::{
    WeatherCondition, WeatherConfig, WeatherCredentialStore, WeatherUnits,
};
use crate::metrics::analytics::{FtpConfidence, PowerProfile, RiderType};
use crate::metrics::zones::{HRZones, PowerZones};
use crate::sensors::InclineConfig;
use crate::storage::config::{
    AccessibilitySettings, LocaleSettings, Theme, ThemePreference, Units, UserProfile,
};
use uuid::Uuid;

/// Status of an MQTT connection test.
#[derive(Debug, Clone, PartialEq)]
pub enum MqttTestStatus {
    /// No test has been run
    Idle,
    /// Test is currently running
    Testing,
    /// Test completed successfully
    Success {
        /// Success message
        message: String,
        /// Time the test was completed
        timestamp: std::time::Instant,
    },
    /// Test failed
    Failed {
        /// Error message describing the failure
        message: String,
        /// Time the test was completed
        timestamp: std::time::Instant,
    },
}

impl Default for MqttTestStatus {
    fn default() -> Self {
        Self::Idle
    }
}

/// Status of a fan speed test cycle.
#[derive(Debug, Clone, PartialEq)]
pub enum FanTestStatus {
    /// No test has been run
    Idle,
    /// Test is currently running, cycling through speeds
    Testing {
        /// Current speed being tested (0-100)
        current_speed: u8,
        /// Profile name being tested
        profile_name: String,
    },
    /// Test completed successfully
    Success {
        /// Success message
        message: String,
        /// Time the test was completed
        timestamp: std::time::Instant,
    },
    /// Test failed
    Failed {
        /// Error message describing the failure
        message: String,
        /// Time the test was completed
        timestamp: std::time::Instant,
    },
}

impl Default for FanTestStatus {
    fn default() -> Self {
        Self::Idle
    }
}

/// Status of weather location auto-detection.
#[derive(Debug, Clone, PartialEq)]
pub enum GeolocationStatus {
    /// No detection has been run
    Idle,
    /// Detection is currently running
    Detecting,
    /// Detection completed successfully
    Success {
        /// Success message (city name, etc.)
        message: String,
        /// Time the detection was completed
        timestamp: std::time::Instant,
    },
    /// Detection failed
    Failed {
        /// Error message describing the failure
        message: String,
        /// Time the detection was completed
        timestamp: std::time::Instant,
    },
}

impl Default for GeolocationStatus {
    fn default() -> Self {
        Self::Idle
    }
}

/// Status of weather API key operations.
#[derive(Debug, Clone, PartialEq)]
pub enum WeatherApiKeyStatus {
    /// No operation in progress
    Idle,
    /// API key was saved successfully
    Saved {
        /// Time the key was saved
        timestamp: std::time::Instant,
    },
    /// API key was cleared successfully
    Cleared {
        /// Time the key was cleared
        timestamp: std::time::Instant,
    },
    /// Operation failed
    Failed {
        /// Error message describing the failure
        message: String,
        /// Time the operation failed
        timestamp: std::time::Instant,
    },
}

impl Default for WeatherApiKeyStatus {
    fn default() -> Self {
        Self::Idle
    }
}

/// Settings screen state.
pub struct SettingsScreen {
    /// Current user profile being edited
    pub profile: UserProfile,
    /// Original profile (for cancel/reset)
    original_profile: UserProfile,
    /// Has unsaved changes
    pub has_changes: bool,
    /// Validation error message
    pub error_message: Option<String>,
    /// Show zone editor
    show_power_zones: bool,
    show_hr_zones: bool,
    /// Auto-calculate zones from FTP/HR
    auto_calculate_power_zones: bool,
    auto_calculate_hr_zones: bool,
    /// Temporary input buffers for numeric fields
    ftp_input: String,
    max_hr_input: String,
    resting_hr_input: String,
    weight_input: String,
    height_input: String,
    /// T076: FTP confidence from auto-detection
    pub ftp_confidence: Option<FtpConfidence>,
    /// T124: Rider type classification
    pub rider_type: Option<RiderType>,
    /// Power profile for radar display
    pub power_profile: Option<PowerProfile>,
    /// T146: Immersion effect settings
    pub immersion_settings: ImmersionSettings,
    /// T042: Incline/slope mode settings
    pub incline_config: InclineConfig,
    /// Input buffers for incline settings
    incline_rider_weight_input: String,
    incline_bike_weight_input: String,
    /// T064: Audio alert settings
    pub audio_alert_settings: AudioAlertSettings,
    /// Show/hide audio alerts section
    show_audio_alerts: bool,
    /// Available system voices for TTS
    available_voices: Vec<VoiceInfo>,
    /// Audio engine configuration (volume levels, mute states)
    pub audio_config: AudioConfig,
    /// Show/hide audio settings section
    show_audio_settings: bool,
    /// T072: MQTT configuration
    pub mqtt_config: MqttConfig,
    /// T073: Fan profiles for zone-based fan control
    pub fan_profiles: Vec<FanProfile>,
    /// Show/hide MQTT section
    show_mqtt: bool,
    /// Show/hide fan profiles section
    show_fan_profiles: bool,
    /// MQTT broker port input buffer
    mqtt_port_input: String,
    /// MQTT password input buffer (stored in OS keyring, not in config)
    mqtt_password_input: String,
    /// Credential store for securely saving MQTT passwords to OS keyring
    mqtt_credential_store: MqttCredentialStore,
    /// Status of MQTT connection test
    pub mqtt_test_status: MqttTestStatus,
    /// Flag indicating MQTT test was requested
    mqtt_test_requested: bool,
    /// Editing fan profile (index, if editing)
    editing_fan_profile: Option<usize>,
    /// Status of fan speed test cycle
    pub fan_test_status: FanTestStatus,
    /// Flag indicating fan test was requested (profile_id, mqtt_config, fan_profile)
    fan_test_requested: Option<(Uuid, MqttConfig, FanProfile)>,
    /// T100: Weather configuration
    pub weather_config: WeatherConfig,
    /// T100: Show/hide weather section
    show_weather: bool,
    /// T100: Weather latitude input buffer
    weather_lat_input: String,
    /// T100: Weather longitude input buffer
    weather_lon_input: String,
    /// T100: Weather temperature override input buffer
    weather_temp_override_input: String,
    /// Status of weather location auto-detection
    pub geolocation_status: GeolocationStatus,
    /// Flag indicating geolocation was requested
    geolocation_requested: bool,
    /// Weather API key input buffer (stored in OS keyring, not in config)
    weather_api_key_input: String,
    /// Credential store for securely saving weather API keys to OS keyring
    weather_credential_store: WeatherCredentialStore,
    /// Status of weather API key operations
    pub weather_api_key_status: WeatherApiKeyStatus,
    /// T109: Sync/platform configuration
    pub sync_config: SyncConfig,
    /// T109: Show/hide sync section
    show_sync: bool,
    /// T109: Connected platform states (for display)
    pub platform_states: Vec<(SyncPlatform, bool)>,
    /// T092: HID device settings
    pub hid_settings: HidSettings,
    /// T092: Show/hide HID section
    show_hid: bool,
    /// T047, T060, T065, T113, T131: Accessibility settings
    pub accessibility_settings: AccessibilitySettings,
    /// T047: Show/hide accessibility section
    show_accessibility: bool,
    /// T065: Theme preference (Follow System, Light, Dark)
    pub theme_preference: ThemePreference,
    /// T113: Locale/language settings
    pub locale_settings: LocaleSettings,
    /// T060: Restart onboarding flag
    pub restart_onboarding_requested: bool,
    /// T092: TV Mode enabled
    pub tv_mode_enabled: bool,
    /// T092: TV Mode font scale (1.5-3.0)
    pub tv_mode_font_scale: f32,
    /// T022: Pending navigation action from sync section
    pending_navigation: Option<SettingsAction>,
    /// T047: Mobile companion app settings
    pub companion_config: crate::companion::types::CompanionConfig,
    /// T047: Show/hide companion section
    show_companion: bool,
    /// T047: Port input buffer for companion server
    companion_port_input: String,
    /// T047: Current PIN (for display when server running)
    companion_current_pin: Option<String>,
    /// T047: Server running status
    companion_server_running: bool,
    /// T048: Cached QR code module data for rendering
    companion_qr_data: Option<Vec<Vec<bool>>>,
    /// T048: Connection URL for display and copy
    companion_connection_url: Option<String>,
    /// T048: Flag indicating PIN regeneration was requested
    pub regenerate_pin_requested: bool,
    /// T048: Flag indicating URL copy was requested
    pub copy_url_requested: bool,
    /// T049: Connected companion clients
    companion_clients: Vec<crate::companion::types::CompanionClient>,
    /// T049: Session ID of client to disconnect (if any)
    pub disconnect_companion_session_id: Option<uuid::Uuid>,
}

/// Configuration for a specific alert type (voice vs. sound)
#[derive(Debug, Clone)]
pub struct AlertTypeConfig {
    /// Whether this alert uses voice announcement
    pub use_voice: bool,
    /// Whether this alert plays a sound effect
    pub play_sound: bool,
}

impl Default for AlertTypeConfig {
    fn default() -> Self {
        Self {
            use_voice: true,
            play_sound: true,
        }
    }
}

impl AlertTypeConfig {
    /// Create with voice only (no sound effect)
    pub fn voice_only() -> Self {
        Self {
            use_voice: true,
            play_sound: false,
        }
    }

    /// Create with sound only (no voice)
    pub fn sound_only() -> Self {
        Self {
            use_voice: false,
            play_sound: true,
        }
    }
}

/// T064: Audio alert settings for voice alerts and notifications.
#[derive(Debug, Clone)]
pub struct AudioAlertSettings {
    /// Master voice alerts enabled
    pub voice_alerts_enabled: bool,
    /// Volume for voice alerts (0.0-1.0)
    pub voice_volume: f32,
    /// Speech rate (0.5-2.0, 1.0 is normal)
    pub speech_rate: f32,
    /// Preferred voice ID (system-specific identifier)
    pub preferred_voice: Option<String>,
    /// Workout alerts enabled (start, intervals, countdown, complete)
    pub workout_alerts_enabled: bool,
    /// Zone change alerts enabled (power zone, HR zone changes)
    pub zone_alerts_enabled: bool,
    /// Sensor alerts enabled (connect, disconnect, low battery)
    pub sensor_alerts_enabled: bool,
    /// Achievement alerts enabled (PRs, milestones)
    pub achievement_alerts_enabled: bool,
    /// Interval countdown threshold (seconds before interval change)
    pub countdown_threshold_secs: u32,
    /// Zone change debounce time (minimum seconds between zone alerts)
    pub zone_debounce_secs: u32,
    /// Per-alert-type voice/sound configuration
    pub alert_type_configs: HashMap<AlertType, AlertTypeConfig>,
}

impl AudioAlertSettings {
    /// Get the list of user-configurable alert types
    /// These are the most common alerts users may want to customize
    fn configurable_alert_types() -> Vec<AlertType> {
        vec![
            // Workout alerts
            AlertType::WorkoutStart,
            AlertType::IntervalChange,
            AlertType::IntervalCountdown,
            AlertType::WorkoutComplete,
            AlertType::RecoveryStart,
            // Power alerts
            AlertType::PowerZoneChange,
            AlertType::PowerTooHigh,
            AlertType::PowerTooLow,
            // Heart rate alerts
            AlertType::HeartRateZoneChange,
            AlertType::HeartRateTooHigh,
            AlertType::HeartRateTooLow,
            // Sensor alerts
            AlertType::SensorConnected,
            AlertType::SensorDisconnected,
            // Milestone alerts
            AlertType::DistanceMilestone,
            AlertType::TimeMilestone,
        ]
    }

    /// Create default alert type configurations
    fn default_alert_type_configs() -> HashMap<AlertType, AlertTypeConfig> {
        let mut configs = HashMap::new();
        for alert_type in Self::configurable_alert_types() {
            configs.insert(alert_type, AlertTypeConfig::default());
        }
        configs
    }

    /// Get config for an alert type, with defaults
    pub fn get_alert_type_config(&self, alert_type: AlertType) -> AlertTypeConfig {
        self.alert_type_configs
            .get(&alert_type)
            .cloned()
            .unwrap_or_default()
    }

    /// Set config for an alert type
    pub fn set_alert_type_config(&mut self, alert_type: AlertType, config: AlertTypeConfig) {
        self.alert_type_configs.insert(alert_type, config);
    }
}

impl Default for AudioAlertSettings {
    fn default() -> Self {
        Self {
            voice_alerts_enabled: true,
            voice_volume: 0.8,
            speech_rate: 1.0,
            preferred_voice: None,
            workout_alerts_enabled: true,
            zone_alerts_enabled: true,
            sensor_alerts_enabled: true,
            achievement_alerts_enabled: true,
            countdown_threshold_secs: 10,
            zone_debounce_secs: 5,
            alert_type_configs: AudioAlertSettings::default_alert_type_configs(),
        }
    }
}

/// T092: HID device settings for button mapping UI.
#[derive(Debug, Clone)]
pub struct HidSettings {
    /// Master HID support enabled
    pub enabled: bool,
    /// Detected HID devices
    pub devices: Vec<HidDevice>,
    /// Device configurations (persisted)
    pub device_configs: Vec<HidDeviceConfig>,
    /// Currently selected device for mapping
    pub selected_device: Option<Uuid>,
    /// Learning mode: waiting for button press
    pub learning_mode: bool,
    /// The device for which learning mode was started
    pub learning_device_id: Option<Uuid>,
    /// The mapping slot being configured (device_id, button_index)
    pub learning_target: Option<(Uuid, usize)>,
    /// Last learned button code
    pub learned_button_code: Option<u8>,
    /// Action being selected for new mapping
    pub selecting_action_for: Option<(Uuid, u8)>,
    /// Flag indicating a device scan was requested
    pub scan_requested: bool,
    /// Flag indicating learning mode start was requested (device_id)
    pub learning_mode_start_requested: Option<Uuid>,
    /// Flag indicating learning mode cancel was requested
    pub learning_mode_cancel_requested: bool,
}

impl Default for HidSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            devices: Vec::new(),
            device_configs: Vec::new(),
            selected_device: None,
            learning_mode: false,
            learning_device_id: None,
            learning_target: None,
            learned_button_code: None,
            selecting_action_for: None,
            scan_requested: false,
            learning_mode_start_requested: None,
            learning_mode_cancel_requested: false,
        }
    }
}

impl HidSettings {
    /// Create from HidConfig
    pub fn from_config(config: &HidConfig) -> Self {
        Self {
            enabled: config.enabled,
            devices: Vec::new(),
            device_configs: config.devices.clone(),
            selected_device: None,
            learning_mode: false,
            learning_device_id: None,
            learning_target: None,
            learned_button_code: None,
            selecting_action_for: None,
            scan_requested: false,
            learning_mode_start_requested: None,
            learning_mode_cancel_requested: false,
        }
    }

    /// Update detected devices
    pub fn set_devices(&mut self, devices: Vec<HidDevice>) {
        self.devices = devices;
        // Auto-select first device if none selected
        if self.selected_device.is_none() && !self.devices.is_empty() {
            self.selected_device = Some(self.devices[0].id);
        }
    }

    /// Get config for a device
    pub fn get_device_config(&self, device_id: &Uuid) -> Option<&HidDeviceConfig> {
        self.device_configs
            .iter()
            .find(|c| &c.device_id == device_id)
    }

    /// Get or create mutable config for a device.
    ///
    /// When creating a new config for a known device (e.g., Stream Deck),
    /// default button mappings are automatically applied so users have
    /// useful controls out of the box.
    pub fn get_or_create_device_config(&mut self, device: &HidDevice) -> &mut HidDeviceConfig {
        let device_id = device.id;
        if !self.device_configs.iter().any(|c| c.device_id == device_id) {
            // Get default mappings for known devices (e.g., Stream Deck variants)
            let default_mappings = get_default_mappings(device.vendor_id, device.product_id);
            if !default_mappings.is_empty() {
                tracing::info!(
                    "Creating config for {} with {} default button mappings",
                    device.name,
                    default_mappings.len()
                );
            }

            self.device_configs.push(HidDeviceConfig {
                device_id,
                vendor_id: device.vendor_id,
                product_id: device.product_id,
                name: device.name.clone(),
                enabled: true,
                mappings: default_mappings,
            });
        }
        self.device_configs
            .iter_mut()
            .find(|c| c.device_id == device_id)
            .unwrap()
    }

    /// Convert to HidConfig for saving
    pub fn to_config(&self) -> HidConfig {
        HidConfig {
            enabled: self.enabled,
            devices: self.device_configs.clone(),
            reconnect_delay_ms: 1000,
            auto_reconnect: true,
        }
    }
}

/// T146: Immersion effect settings
#[derive(Debug, Clone)]
pub struct ImmersionSettings {
    /// Enable visual immersion effects (vignette, color grading)
    pub visual_effects_enabled: bool,
    /// Enable audio effects (breathing, heartbeat, environment)
    pub audio_effects_enabled: bool,
    /// Enable effort-based vignette
    pub vignette_enabled: bool,
    /// Enable effort-based color grading
    pub color_grading_enabled: bool,
    /// Enable breathing sounds at high effort
    pub breathing_sounds_enabled: bool,
    /// Enable heartbeat sounds at very high effort
    pub heartbeat_sounds_enabled: bool,
    /// Enable environmental audio (wind, rain, birds)
    pub environment_audio_enabled: bool,
    /// Enable cyclist audio (tire roll, drivetrain)
    pub cyclist_audio_enabled: bool,
    /// Master audio volume (0.0-1.0)
    pub audio_volume: f32,
}

impl Default for ImmersionSettings {
    fn default() -> Self {
        Self {
            visual_effects_enabled: true,
            audio_effects_enabled: true,
            vignette_enabled: true,
            color_grading_enabled: true,
            breathing_sounds_enabled: true,
            heartbeat_sounds_enabled: true,
            environment_audio_enabled: true,
            cyclist_audio_enabled: true,
            audio_volume: 0.8,
        }
    }
}

/// Settings for testing voice preview.
#[derive(Debug, Clone, PartialEq)]
pub struct TestVoiceSettings {
    /// The voice ID to use (None = system default)
    pub voice_id: Option<String>,
    /// Volume level (0.0-1.0)
    pub volume: f32,
    /// Speech rate (0.5-2.0, 1.0 is normal)
    pub rate: f32,
}

/// Actions that can result from the settings screen.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsAction {
    /// No action
    None,
    /// Save changes and go back
    Save,
    /// Cancel changes and go back
    Cancel,
    /// Test/preview the current voice settings
    TestVoice(TestVoiceSettings),
    /// Test/preview an audio sound (countdown, achievement, milestone, etc.)
    TestAudio(AudioTestType),
    /// Audio configuration changed (auto-save)
    AudioConfigChanged(AudioConfig),
    /// Scan for HID devices
    ScanHidDevices,
    /// Start learning mode for a specific device
    StartLearningMode(Uuid),
    /// Stop/cancel learning mode
    StopLearningMode,
    /// Test MQTT broker connection
    TestMqttConnection(MqttConfig),
    /// Test fan by cycling through speeds (profile, mqtt_config)
    TestFan(FanProfile, MqttConfig),
    /// Navigate to Strava settings screen
    NavigateToStravaSettings,
    /// Navigate to TrainingPeaks settings screen
    NavigateToTrainingPeaksSettings,
    /// Auto-detect weather location using IP geolocation
    AutoDetectWeatherLocation,
    /// Save weather API key to OS keyring
    SaveWeatherApiKey(String),
    /// Clear weather API key from OS keyring
    ClearWeatherApiKey,
    /// Navigate to Garmin Connect settings screen
    NavigateToGarminSettings,
}

impl SettingsScreen {
    /// Create a new settings screen with the given profile.
    pub fn new(profile: UserProfile) -> Self {
        let ftp_input = profile.ftp.to_string();
        let max_hr_input = profile.max_hr.map(|v| v.to_string()).unwrap_or_default();
        let resting_hr_input = profile
            .resting_hr
            .map(|v| v.to_string())
            .unwrap_or_default();
        let weight_input = format!("{:.1}", profile.weight_kg);
        let height_input = profile.height_cm.map(|v| v.to_string()).unwrap_or_default();
        let auto_power = !profile.power_zones.custom;
        let auto_hr = profile.hr_zones.as_ref().map(|z| !z.custom).unwrap_or(true);

        Self {
            original_profile: profile.clone(),
            profile,
            has_changes: false,
            error_message: None,
            show_power_zones: false,
            show_hr_zones: false,
            auto_calculate_power_zones: auto_power,
            auto_calculate_hr_zones: auto_hr,
            ftp_input,
            max_hr_input,
            resting_hr_input,
            weight_input,
            height_input,
            ftp_confidence: None,
            rider_type: None,
            power_profile: None,
            immersion_settings: ImmersionSettings::default(),
            incline_config: InclineConfig::default(),
            incline_rider_weight_input: "75.0".to_string(),
            incline_bike_weight_input: "10.0".to_string(),
            audio_alert_settings: AudioAlertSettings::default(),
            show_audio_alerts: false,
            available_voices: Vec::new(),
            mqtt_config: MqttConfig::default(),
            fan_profiles: vec![FanProfile::default()],
            show_mqtt: false,
            show_fan_profiles: false,
            mqtt_port_input: "1883".to_string(),
            mqtt_password_input: String::new(),
            mqtt_credential_store: MqttCredentialStore::new(),
            mqtt_test_status: MqttTestStatus::Idle,
            mqtt_test_requested: false,
            editing_fan_profile: None,
            fan_test_status: FanTestStatus::Idle,
            fan_test_requested: None,
            weather_config: WeatherConfig::default(),
            show_weather: false,
            weather_lat_input: "0.0".to_string(),
            weather_lon_input: "0.0".to_string(),
            weather_temp_override_input: "20".to_string(),
            geolocation_status: GeolocationStatus::Idle,
            geolocation_requested: false,
            weather_api_key_input: String::new(),
            weather_credential_store: WeatherCredentialStore::new(),
            weather_api_key_status: WeatherApiKeyStatus::Idle,
            sync_config: SyncConfig::default(),
            show_sync: false,
            platform_states: vec![
                (SyncPlatform::Strava, false),
                (SyncPlatform::GarminConnect, false),
                (SyncPlatform::TrainingPeaks, false),
                (SyncPlatform::IntervalsIcu, false),
            ],
            audio_config: AudioConfig::default(),
            show_audio_settings: false,
            hid_settings: HidSettings::default(),
            show_hid: false,
            accessibility_settings: AccessibilitySettings::default(),
            show_accessibility: false,
            theme_preference: ThemePreference::FollowSystem,
            locale_settings: LocaleSettings::default(),
            restart_onboarding_requested: false,
            tv_mode_enabled: false,
            tv_mode_font_scale: 2.0,
            pending_navigation: None,
            companion_config: crate::companion::types::CompanionConfig::default(),
            show_companion: false,
            companion_port_input: "9876".to_string(),
            companion_current_pin: None,
            companion_server_running: false,
            companion_qr_data: None,
            companion_connection_url: None,
            regenerate_pin_requested: false,
            copy_url_requested: false,
            companion_clients: Vec::new(),
            disconnect_companion_session_id: None,
        }
    }

    /// Set weather configuration.
    /// T100: Weather settings management.
    pub fn set_weather_config(&mut self, config: WeatherConfig) {
        self.weather_lat_input = format!("{:.4}", config.latitude);
        self.weather_lon_input = format!("{:.4}", config.longitude);
        // Initialize temperature override input from config or use default based on units
        self.weather_temp_override_input = config
            .override_temperature
            .map(|t| format!("{:.0}", t))
            .unwrap_or_else(|| match config.units {
                WeatherUnits::Metric => "20".to_string(),
                WeatherUnits::Imperial => "68".to_string(),
            });
        self.weather_config = config;
    }

    /// Get current weather configuration.
    pub fn get_weather_config(&self) -> &WeatherConfig {
        &self.weather_config
    }

    /// Check if geolocation was requested.
    pub fn was_geolocation_requested(&mut self) -> bool {
        std::mem::take(&mut self.geolocation_requested)
    }

    /// Set geolocation status to detecting (in progress).
    pub fn set_geolocation_detecting(&mut self) {
        self.geolocation_status = GeolocationStatus::Detecting;
    }

    /// Set geolocation result with latitude, longitude, and optional city name.
    /// Updates the weather config with the detected location.
    pub fn set_geolocation_result(
        &mut self,
        latitude: f64,
        longitude: f64,
        city_name: Option<String>,
    ) {
        // Update the config with detected coordinates
        self.weather_config.latitude = latitude;
        self.weather_config.longitude = longitude;
        self.weather_config.city_name = city_name.clone();

        // Update input buffers
        self.weather_lat_input = format!("{:.4}", latitude);
        self.weather_lon_input = format!("{:.4}", longitude);

        // Set success status
        let message = city_name.unwrap_or_else(|| format!("{:.4}, {:.4}", latitude, longitude));
        self.geolocation_status = GeolocationStatus::Success {
            message,
            timestamp: std::time::Instant::now(),
        };

        self.has_changes = true;
    }

    /// Set geolocation error.
    pub fn set_geolocation_error(&mut self, error: String) {
        self.geolocation_status = GeolocationStatus::Failed {
            message: error,
            timestamp: std::time::Instant::now(),
        };
    }

    /// Get the current geolocation status.
    pub fn get_geolocation_status(&self) -> &GeolocationStatus {
        &self.geolocation_status
    }

    /// Set weather API key saved status.
    pub fn set_weather_api_key_saved(&mut self) {
        self.weather_api_key_status = WeatherApiKeyStatus::Saved {
            timestamp: std::time::Instant::now(),
        };
        self.weather_config.api_key_configured = true;
        self.has_changes = true;
    }

    /// Set weather API key cleared status.
    pub fn set_weather_api_key_cleared(&mut self) {
        self.weather_api_key_status = WeatherApiKeyStatus::Cleared {
            timestamp: std::time::Instant::now(),
        };
        self.weather_config.api_key_configured = false;
        self.weather_api_key_input.clear();
        self.has_changes = true;
    }

    /// Set weather API key error status.
    pub fn set_weather_api_key_error(&mut self, error: String) {
        self.weather_api_key_status = WeatherApiKeyStatus::Failed {
            message: error,
            timestamp: std::time::Instant::now(),
        };
    }

    /// Get the current weather API key status.
    pub fn get_weather_api_key_status(&self) -> &WeatherApiKeyStatus {
        &self.weather_api_key_status
    }

    /// Get a reference to the weather credential store.
    /// Use this to store or retrieve API keys from the OS keyring.
    pub fn weather_credential_store(&self) -> &WeatherCredentialStore {
        &self.weather_credential_store
    }

    /// Set MQTT configuration.
    /// T072: MQTT settings management.
    /// Also retrieves the password from OS keyring if username is set.
    pub fn set_mqtt_config(&mut self, config: MqttConfig) {
        self.mqtt_port_input = config.broker_port.to_string();

        // Try to load password from keyring if username is set
        self.mqtt_password_input = if let Some(username) = &config.username {
            if !username.is_empty() {
                match self
                    .mqtt_credential_store
                    .get_password(username, &config.broker_host)
                {
                    Ok(Some(password)) => password,
                    Ok(None) => String::new(),
                    Err(e) => {
                        tracing::warn!("Failed to retrieve MQTT password from keyring: {}", e);
                        String::new()
                    }
                }
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        self.mqtt_config = config;
    }

    /// Get current MQTT configuration.
    pub fn get_mqtt_config(&self) -> &MqttConfig {
        &self.mqtt_config
    }

    /// Get a reference to the MQTT credential store.
    /// Use this to store or retrieve passwords from the OS keyring.
    pub fn mqtt_credential_store(&self) -> &MqttCredentialStore {
        &self.mqtt_credential_store
    }

    /// Set the MQTT test status.
    /// Called by app.rs after a connection test completes.
    pub fn set_mqtt_test_result(&mut self, success: bool, message: String) {
        if success {
            self.mqtt_test_status = MqttTestStatus::Success {
                message,
                timestamp: std::time::Instant::now(),
            };
        } else {
            self.mqtt_test_status = MqttTestStatus::Failed {
                message,
                timestamp: std::time::Instant::now(),
            };
        }
    }

    /// Set MQTT test status to testing (in progress).
    /// Called by app.rs when starting a connection test.
    pub fn set_mqtt_testing(&mut self) {
        self.mqtt_test_status = MqttTestStatus::Testing;
    }

    /// Set the fan test status result.
    /// Called by app.rs after a fan test completes.
    pub fn set_fan_test_result(&mut self, success: bool, message: String) {
        if success {
            self.fan_test_status = FanTestStatus::Success {
                message,
                timestamp: std::time::Instant::now(),
            };
        } else {
            self.fan_test_status = FanTestStatus::Failed {
                message,
                timestamp: std::time::Instant::now(),
            };
        }
    }

    /// Set fan test status to testing (in progress).
    /// Called by app.rs when starting a fan test.
    pub fn set_fan_testing(&mut self, profile_name: String, current_speed: u8) {
        self.fan_test_status = FanTestStatus::Testing {
            current_speed,
            profile_name,
        };
    }

    /// Update the current speed during fan testing.
    /// Called by app.rs during the test cycle.
    pub fn update_fan_test_speed(&mut self, speed: u8) {
        if let FanTestStatus::Testing {
            ref mut current_speed,
            ..
        } = self.fan_test_status
        {
            *current_speed = speed;
        }
    }

    /// Set incline configuration.
    pub fn set_incline_config(&mut self, config: InclineConfig) {
        self.incline_rider_weight_input = format!("{:.1}", config.rider_weight_kg);
        self.incline_bike_weight_input = format!("{:.1}", config.bike_weight_kg);
        self.incline_config = config;
    }

    /// Get current incline configuration.
    pub fn get_incline_config(&self) -> &InclineConfig {
        &self.incline_config
    }

    /// Set audio engine configuration.
    pub fn set_audio_config(&mut self, config: AudioConfig) {
        self.audio_config = config;
    }

    /// Get current audio engine configuration.
    pub fn get_audio_config(&self) -> &AudioConfig {
        &self.audio_config
    }

    /// Set companion server configuration.
    /// T047: Configure companion server from loaded config.
    pub fn set_companion_config(&mut self, config: crate::companion::types::CompanionConfig) {
        self.companion_port_input = config.port.to_string();
        self.companion_config = config;
    }

    /// Get current companion configuration.
    pub fn get_companion_config(&self) -> &crate::companion::types::CompanionConfig {
        &self.companion_config
    }

    /// Update companion server status.
    /// T047, T048: Update UI to reflect server running state, current PIN, QR data, and URL.
    pub fn set_companion_status(&mut self, is_running: bool, current_pin: Option<String>) {
        self.companion_server_running = is_running;
        self.companion_current_pin = current_pin;
    }

    /// T048: Set companion QR code data for display.
    ///
    /// The QR data is a 2D vector of booleans where `true` represents a dark module.
    /// The URL is the WebSocket connection URL for copying.
    pub fn set_companion_qr_data(
        &mut self,
        qr_data: Option<Vec<Vec<bool>>>,
        connection_url: Option<String>,
    ) {
        self.companion_qr_data = qr_data;
        self.companion_connection_url = connection_url;
    }

    /// T048: Check if PIN regeneration was requested.
    pub fn take_regenerate_pin_request(&mut self) -> bool {
        let requested = self.regenerate_pin_requested;
        self.regenerate_pin_requested = false;
        requested
    }

    /// T048: Check if URL copy was requested.
    pub fn take_copy_url_request(&mut self) -> Option<String> {
        if self.copy_url_requested {
            self.copy_url_requested = false;
            self.companion_connection_url.clone()
        } else {
            None
        }
    }

    /// T049: Update the list of connected companion clients.
    ///
    /// This should be called periodically from the main app to update
    /// the connected devices display in the settings panel.
    pub fn set_companion_clients(
        &mut self,
        clients: Vec<crate::companion::types::CompanionClient>,
    ) {
        self.companion_clients = clients;
    }

    /// T049: Get the number of connected companion clients.
    pub fn companion_client_count(&self) -> usize {
        self.companion_clients.len()
    }

    /// T049: Take the disconnect request (returns session ID to disconnect).
    ///
    /// Call this from the main app loop to check if a disconnect was requested
    /// and handle it by calling `CompanionServer::disconnect_client()`.
    pub fn take_disconnect_companion_request(&mut self) -> Option<uuid::Uuid> {
        self.disconnect_companion_session_id.take()
    }

    /// Set FTP confidence from auto-detection.
    /// T076: Display current FTP with confidence on profile screen.
    pub fn set_ftp_confidence(&mut self, confidence: Option<FtpConfidence>) {
        self.ftp_confidence = confidence;
    }

    /// Set rider type classification.
    /// T124: Add rider type display to profile screen.
    pub fn set_rider_type(&mut self, rider_type: Option<RiderType>, profile: Option<PowerProfile>) {
        self.rider_type = rider_type;
        self.power_profile = profile;
    }

    /// Set available voices for TTS voice selection.
    /// Called from the app with voices from the audio engine's TTS provider.
    pub fn set_available_voices(&mut self, voices: Vec<VoiceInfo>) {
        self.available_voices = voices;
    }

    /// Get available voices for TTS.
    pub fn available_voices(&self) -> &[VoiceInfo] {
        &self.available_voices
    }

    /// Update the profile (e.g., after loading from database).
    pub fn set_profile(&mut self, profile: UserProfile) {
        self.original_profile = profile.clone();
        self.profile = profile;
        self.has_changes = false;
        self.sync_inputs();
    }

    /// Sync input buffers from profile values.
    fn sync_inputs(&mut self) {
        self.ftp_input = self.profile.ftp.to_string();
        self.max_hr_input = self
            .profile
            .max_hr
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.resting_hr_input = self
            .profile
            .resting_hr
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.weight_input = format!("{:.1}", self.profile.weight_kg);
        self.height_input = self
            .profile
            .height_cm
            .map(|v| v.to_string())
            .unwrap_or_default();
    }

    /// Render the settings screen.
    pub fn show(&mut self, ui: &mut Ui) -> SettingsAction {
        let mut action = SettingsAction::None;

        // Header
        ui.horizontal(|ui| {
            ui.heading("Settings");

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.has_changes,
                        egui::Button::new("Save").fill(Color32::from_rgb(52, 168, 83)),
                    )
                    .clicked()
                    && self.validate()
                {
                    action = SettingsAction::Save;
                }

                if ui.button("Cancel").clicked() {
                    action = SettingsAction::Cancel;
                }
            });
        });

        ui.separator();

        // Error message
        if let Some(ref error) = self.error_message {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("⚠ {}", error)).color(Color32::from_rgb(234, 67, 53)),
                );
            });
            ui.add_space(8.0);
        }

        // Scrollable content
        ScrollArea::vertical().show(ui, |ui| {
            ui.set_min_width(ui.available_width());

            // Profile section
            self.render_profile_section(ui);

            ui.add_space(16.0);

            // T124: Rider type section
            self.render_rider_type_section(ui);

            ui.add_space(16.0);

            // Power zones section
            self.render_power_zones_section(ui);

            ui.add_space(16.0);

            // HR zones section
            self.render_hr_zones_section(ui);

            ui.add_space(16.0);

            // Preferences section
            self.render_preferences_section(ui);

            ui.add_space(16.0);

            // T100: Weather settings section
            self.render_weather_section(ui);

            ui.add_space(16.0);

            // T146: Immersion effects section
            self.render_immersion_section(ui);

            ui.add_space(16.0);

            // Audio settings section (volume controls, mute states, test sounds)
            if let Some(audio_action) = self.render_audio_settings_section(ui) {
                action = audio_action;
            }

            ui.add_space(16.0);

            // T064: Audio alerts section
            if let Some(alerts_action) = self.render_audio_alerts_section(ui) {
                action = alerts_action;
            }

            ui.add_space(16.0);

            // T042: Incline mode section
            self.render_incline_section(ui);

            ui.add_space(16.0);

            // T072: MQTT settings section
            self.render_mqtt_section(ui);

            ui.add_space(16.0);

            // T073: Fan profile configuration section
            self.render_fan_profiles_section(ui);

            ui.add_space(16.0);

            // T109: Platform sync configuration section
            self.render_sync_section(ui);

            ui.add_space(16.0);

            // T092: HID device settings section
            self.render_hid_section(ui);

            ui.add_space(16.0);

            // T047: Mobile companion app settings section
            self.render_companion_section(ui);

            ui.add_space(16.0);

            // T047, T060, T065, T113, T131: Accessibility settings section
            self.render_accessibility_section(ui);

            ui.add_space(32.0);
        });

        // Check if MQTT test was requested
        if self.mqtt_test_requested {
            self.mqtt_test_requested = false;
            self.mqtt_test_status = MqttTestStatus::Testing;
            return SettingsAction::TestMqttConnection(self.mqtt_config.clone());
        }

        // Check if fan test was requested
        if let Some((_, mqtt_config, fan_profile)) = self.fan_test_requested.take() {
            self.fan_test_status = FanTestStatus::Testing {
                current_speed: 0,
                profile_name: fan_profile.name.clone(),
            };
            return SettingsAction::TestFan(fan_profile, mqtt_config);
        }

        // T022: Check for pending navigation from sync section
        if let Some(nav_action) = self.pending_navigation.take() {
            return nav_action;
        }

        // Check if HID device scan was requested
        if self.hid_settings.scan_requested {
            self.hid_settings.scan_requested = false;
            return SettingsAction::ScanHidDevices;
        }

        // Check if HID learning mode start was requested
        if let Some(device_id) = self.hid_settings.learning_mode_start_requested.take() {
            return SettingsAction::StartLearningMode(device_id);
        }

        // Check if HID learning mode cancel was requested
        if self.hid_settings.learning_mode_cancel_requested {
            self.hid_settings.learning_mode_cancel_requested = false;
            return SettingsAction::StopLearningMode;
        }

        // Check if weather location auto-detect was requested
        if self.geolocation_requested {
            self.geolocation_requested = false;
            self.geolocation_status = GeolocationStatus::Detecting;
            return SettingsAction::AutoDetectWeatherLocation;
        }

        action
    }

    /// Render the profile section.
    fn render_profile_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.label(RichText::new("Profile").size(18.0).strong());
            ui.add_space(8.0);

            egui::Grid::new("profile_grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    // Name
                    ui.label("Name:");
                    let name_response = ui.add(
                        egui::TextEdit::singleline(&mut self.profile.name).desired_width(200.0),
                    );
                    if name_response.changed() {
                        self.has_changes = true;
                    }
                    ui.end_row();

                    // FTP with confidence indicator (T076)
                    ui.label("FTP (watts):");
                    ui.horizontal(|ui| {
                        let ftp_response = ui.add(
                            egui::TextEdit::singleline(&mut self.ftp_input).desired_width(100.0),
                        );
                        if ftp_response.changed() {
                            self.has_changes = true;
                            if let Ok(ftp) = self.ftp_input.parse::<u16>() {
                                if UserProfile::validate_ftp(ftp) {
                                    let _ = self.profile.set_ftp(ftp);
                                    if self.auto_calculate_power_zones {
                                        self.profile.power_zones = PowerZones::from_ftp(ftp);
                                    }
                                    self.error_message = None;
                                } else {
                                    self.error_message =
                                        Some("FTP must be between 50 and 600 watts".to_string());
                                }
                            }
                        }

                        // Show confidence badge if auto-detected
                        if let Some(confidence) = &self.ftp_confidence {
                            let (color, label) = match confidence {
                                FtpConfidence::High => (Color32::from_rgb(50, 205, 50), "High"),
                                FtpConfidence::Medium => (Color32::from_rgb(255, 165, 0), "Medium"),
                                FtpConfidence::Low => (Color32::from_rgb(220, 20, 60), "Low"),
                            };
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!("({} confidence)", label))
                                    .color(color)
                                    .small(),
                            );
                        }
                    });
                    ui.end_row();

                    // Weight
                    ui.label("Weight (kg):");
                    let weight_response = ui.add(
                        egui::TextEdit::singleline(&mut self.weight_input).desired_width(100.0),
                    );
                    if weight_response.changed() {
                        self.has_changes = true;
                        if let Ok(weight) = self.weight_input.parse::<f32>() {
                            if UserProfile::validate_weight(weight) {
                                self.profile.weight_kg = weight;
                                self.error_message = None;
                            } else {
                                self.error_message =
                                    Some("Weight must be between 30 and 200 kg".to_string());
                            }
                        }
                    }
                    ui.end_row();

                    // Height
                    ui.label("Height (cm):");
                    let height_response = ui.add(
                        egui::TextEdit::singleline(&mut self.height_input).desired_width(100.0),
                    );
                    if height_response.changed() {
                        self.has_changes = true;
                        if self.height_input.is_empty() {
                            self.profile.height_cm = None;
                        } else if let Ok(height) = self.height_input.parse::<u16>() {
                            if (100..=250).contains(&height) {
                                self.profile.height_cm = Some(height);
                                self.error_message = None;
                            } else {
                                self.error_message =
                                    Some("Height must be between 100 and 250 cm".to_string());
                            }
                        }
                    }
                    ui.end_row();

                    // Max HR
                    ui.label("Max HR (bpm):");
                    let max_hr_response = ui.add(
                        egui::TextEdit::singleline(&mut self.max_hr_input).desired_width(100.0),
                    );
                    if max_hr_response.changed() {
                        self.has_changes = true;
                        self.update_hr_zones();
                    }
                    ui.end_row();

                    // Resting HR
                    ui.label("Resting HR (bpm):");
                    let resting_hr_response = ui.add(
                        egui::TextEdit::singleline(&mut self.resting_hr_input).desired_width(100.0),
                    );
                    if resting_hr_response.changed() {
                        self.has_changes = true;
                        self.update_hr_zones();
                    }
                    ui.end_row();
                });
        });
    }

    /// Update HR zones from max/resting HR inputs.
    fn update_hr_zones(&mut self) {
        let max_hr = if self.max_hr_input.is_empty() {
            None
        } else {
            self.max_hr_input.parse::<u8>().ok()
        };

        let resting_hr = if self.resting_hr_input.is_empty() {
            None
        } else {
            self.resting_hr_input.parse::<u8>().ok()
        };

        self.profile.set_heart_rate(max_hr, resting_hr);

        if self.auto_calculate_hr_zones {
            if let (Some(max), Some(rest)) = (max_hr, resting_hr) {
                if max > rest {
                    self.profile.hr_zones = Some(HRZones::from_hr(max, rest));
                }
            }
        }
    }

    /// Render the power zones section.
    fn render_power_zones_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Power Zones").size(18.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.show_power_zones {
                            "Hide"
                        } else {
                            "Show"
                        })
                        .clicked()
                    {
                        self.show_power_zones = !self.show_power_zones;
                    }
                });
            });

            ui.add_space(4.0);

            // Auto-calculate checkbox
            if ui
                .checkbox(
                    &mut self.auto_calculate_power_zones,
                    "Auto-calculate from FTP",
                )
                .changed()
            {
                self.has_changes = true;
                self.profile.power_zones.custom = !self.auto_calculate_power_zones;
                if self.auto_calculate_power_zones {
                    self.profile.power_zones = PowerZones::from_ftp(self.profile.ftp);
                }
            }

            if self.show_power_zones {
                ui.add_space(8.0);
                self.render_power_zones_table(ui);
            }
        });
    }

    /// Render the power zones table.
    fn render_power_zones_table(&self, ui: &mut Ui) {
        egui::Grid::new("power_zones_grid")
            .num_columns(4)
            .striped(true)
            .spacing([16.0, 4.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Zone").strong());
                ui.label(RichText::new("Name").strong());
                ui.label(RichText::new("% FTP").strong());
                ui.label(RichText::new("Watts").strong());
                ui.end_row();

                let zones = self.profile.power_zones.all_zones();
                for zone in zones {
                    ui.label(format!("Z{}", zone.zone));
                    ui.label(&zone.name);
                    ui.label(format!("{}%-{}%", zone.min_percent, zone.max_percent));
                    let watts_str = if zone.max_watts > 1000 {
                        format!("{}+", zone.min_watts)
                    } else {
                        format!("{}-{}", zone.min_watts, zone.max_watts)
                    };
                    ui.label(watts_str);
                    ui.end_row();
                }
            });
    }

    /// Render the HR zones section.
    fn render_hr_zones_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Heart Rate Zones").size(18.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.show_hr_zones { "Hide" } else { "Show" })
                        .clicked()
                    {
                        self.show_hr_zones = !self.show_hr_zones;
                    }
                });
            });

            if self.profile.hr_zones.is_none() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Enter Max HR and Resting HR to calculate zones")
                        .weak()
                        .italics(),
                );
            } else {
                ui.add_space(4.0);

                // Auto-calculate checkbox
                if ui
                    .checkbox(
                        &mut self.auto_calculate_hr_zones,
                        "Auto-calculate from Max/Resting HR",
                    )
                    .changed()
                {
                    self.has_changes = true;
                    if let Some(ref mut zones) = self.profile.hr_zones {
                        zones.custom = !self.auto_calculate_hr_zones;
                    }
                    if self.auto_calculate_hr_zones {
                        self.update_hr_zones();
                    }
                }

                if self.show_hr_zones {
                    ui.add_space(8.0);
                    self.render_hr_zones_table(ui);
                }
            }
        });
    }

    /// Render the HR zones table.
    fn render_hr_zones_table(&self, ui: &mut Ui) {
        if let Some(ref zones) = self.profile.hr_zones {
            egui::Grid::new("hr_zones_grid")
                .num_columns(4)
                .striped(true)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Zone").strong());
                    ui.label(RichText::new("Name").strong());
                    ui.label(RichText::new("% HRR").strong());
                    ui.label(RichText::new("BPM").strong());
                    ui.end_row();

                    let all_zones = zones.all_zones();
                    for zone in all_zones {
                        ui.label(format!("Z{}", zone.zone));
                        ui.label(&zone.name);
                        // Calculate percentage
                        let hrr = self.profile.max_hr.unwrap_or(180)
                            - self.profile.resting_hr.unwrap_or(60);
                        let rest = self.profile.resting_hr.unwrap_or(60);
                        let min_pct = ((zone.min_bpm - rest) as f32 / hrr as f32 * 100.0) as u8;
                        let max_pct = ((zone.max_bpm - rest) as f32 / hrr as f32 * 100.0) as u8;
                        ui.label(format!("{}%-{}%", min_pct, max_pct));
                        ui.label(format!("{}-{}", zone.min_bpm, zone.max_bpm));
                        ui.end_row();
                    }
                });
        }
    }

    /// Render the preferences section.
    fn render_preferences_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.label(RichText::new("Preferences").size(18.0).strong());
            ui.add_space(8.0);

            egui::Grid::new("preferences_grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    // Units
                    ui.label("Units:");
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(
                                self.profile.units == Units::Metric,
                                "Metric (km, kg)",
                            )
                            .clicked()
                        {
                            self.profile.units = Units::Metric;
                            self.has_changes = true;
                        }
                        if ui
                            .selectable_label(
                                self.profile.units == Units::Imperial,
                                "Imperial (mi, lbs)",
                            )
                            .clicked()
                        {
                            self.profile.units = Units::Imperial;
                            self.has_changes = true;
                        }
                    });
                    ui.end_row();

                    // Theme
                    ui.label("Theme:");
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(self.profile.theme == Theme::Dark, "Dark")
                            .clicked()
                        {
                            self.profile.theme = Theme::Dark;
                            self.has_changes = true;
                        }
                        if ui
                            .selectable_label(self.profile.theme == Theme::Light, "Light")
                            .clicked()
                        {
                            self.profile.theme = Theme::Light;
                            self.has_changes = true;
                        }
                    });
                    ui.end_row();
                });
        });
    }

    /// Render the weather settings section.
    /// T100: Add weather settings to settings screen.
    fn render_weather_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Weather Display").size(18.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.show_weather { "Hide" } else { "Show" })
                        .clicked()
                    {
                        self.show_weather = !self.show_weather;
                    }
                });
            });

            ui.add_space(8.0);

            // Master weather toggle
            if ui
                .checkbox(&mut self.weather_config.enabled, "Enable weather display")
                .on_hover_text("Show current weather conditions during rides")
                .changed()
            {
                self.has_changes = true;
            }

            if self.show_weather {
                ui.add_enabled_ui(self.weather_config.enabled, |ui| {
                    ui.add_space(8.0);

                    // Units selection
                    ui.horizontal(|ui| {
                        ui.label("Temperature units:");
                        if ui
                            .selectable_label(
                                self.weather_config.units == WeatherUnits::Metric,
                                "Celsius (°C)",
                            )
                            .clicked()
                        {
                            self.weather_config.units = WeatherUnits::Metric;
                            self.has_changes = true;
                        }
                        if ui
                            .selectable_label(
                                self.weather_config.units == WeatherUnits::Imperial,
                                "Fahrenheit (°F)",
                            )
                            .clicked()
                        {
                            self.weather_config.units = WeatherUnits::Imperial;
                            self.has_changes = true;
                        }
                    });

                    ui.add_space(8.0);

                    // Location settings
                    ui.label(RichText::new("Location").strong());
                    ui.add_space(4.0);

                    // Display city name if available
                    if let Some(city_name) = &self.weather_config.city_name {
                        if !city_name.is_empty() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("📍").size(14.0));
                                ui.label(RichText::new(city_name).strong());
                            });
                            ui.add_space(4.0);
                        }
                    }

                    egui::Grid::new("weather_location_grid")
                        .num_columns(3)
                        .spacing([8.0, 8.0])
                        .show(ui, |ui| {
                            // Latitude
                            ui.label("Latitude:");
                            let lat_empty = self.weather_lat_input.is_empty();
                            let lat_valid = self.weather_lat_input.parse::<f64>()
                                .map(|lat| (-90.0..=90.0).contains(&lat))
                                .unwrap_or(false);
                            let lat_response = ui.add(
                                egui::TextEdit::singleline(&mut self.weather_lat_input)
                                    .desired_width(100.0)
                                    .text_color(if lat_valid || lat_empty {
                                        ui.visuals().text_color()
                                    } else {
                                        Color32::from_rgb(234, 67, 53)
                                    }),
                            );
                            if lat_response.changed() {
                                // Clear city name when manually editing coordinates
                                self.weather_config.city_name = None;
                                if let Ok(lat) = self.weather_lat_input.parse::<f64>() {
                                    if (-90.0..=90.0).contains(&lat) {
                                        self.weather_config.latitude = lat;
                                        self.has_changes = true;
                                    }
                                }
                            }
                            // Validation hint
                            if !lat_valid && !self.weather_lat_input.is_empty() {
                                ui.label(RichText::new("(-90 to 90)").weak().small());
                            } else {
                                ui.label("");
                            }
                            ui.end_row();

                            // Longitude
                            ui.label("Longitude:");
                            let lon_empty = self.weather_lon_input.is_empty();
                            let lon_valid = self.weather_lon_input.parse::<f64>()
                                .map(|lon| (-180.0..=180.0).contains(&lon))
                                .unwrap_or(false);
                            let lon_response = ui.add(
                                egui::TextEdit::singleline(&mut self.weather_lon_input)
                                    .desired_width(100.0)
                                    .text_color(if lon_valid || lon_empty {
                                        ui.visuals().text_color()
                                    } else {
                                        Color32::from_rgb(234, 67, 53)
                                    }),
                            );
                            if lon_response.changed() {
                                // Clear city name when manually editing coordinates
                                self.weather_config.city_name = None;
                                if let Ok(lon) = self.weather_lon_input.parse::<f64>() {
                                    if (-180.0..=180.0).contains(&lon) {
                                        self.weather_config.longitude = lon;
                                        self.has_changes = true;
                                    }
                                }
                            }
                            // Validation hint
                            if !lon_valid && !self.weather_lon_input.is_empty() {
                                ui.label(RichText::new("(-180 to 180)").weak().small());
                            } else {
                                ui.label("");
                            }
                            ui.end_row();
                        });

                    ui.add_space(8.0);

                    // Auto-detect location button
                    ui.horizontal(|ui| {
                        let is_detecting = matches!(self.geolocation_status, GeolocationStatus::Detecting);
                        let button_text = if is_detecting {
                            "🔄 Detecting..."
                        } else {
                            "📍 Auto-detect location"
                        };

                        if ui.add_enabled(!is_detecting, egui::Button::new(button_text))
                            .on_hover_text("Detect your approximate location using IP geolocation")
                            .clicked()
                        {
                            self.geolocation_requested = true;
                        }

                        // Show geolocation status
                        match &self.geolocation_status {
                            GeolocationStatus::Idle => {}
                            GeolocationStatus::Detecting => {
                                ui.spinner();
                            }
                            GeolocationStatus::Success { message, timestamp } => {
                                // Show success message for 5 seconds
                                if timestamp.elapsed().as_secs() < 5 {
                                    ui.label(
                                        RichText::new(format!("✓ {}", message))
                                            .color(Color32::from_rgb(52, 168, 83))
                                            .small(),
                                    );
                                }
                            }
                            GeolocationStatus::Failed { message, timestamp } => {
                                // Show error message for 10 seconds
                                if timestamp.elapsed().as_secs() < 10 {
                                    ui.label(
                                        RichText::new(format!("✗ {}", message))
                                            .color(Color32::from_rgb(234, 67, 53))
                                            .small(),
                                    );
                                }
                            }
                        }
                    });

                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Or search for your city on maps.google.com and copy coordinates from the URL")
                            .weak()
                            .small(),
                    );

                    ui.add_space(8.0);

                    // API settings
                    ui.label(RichText::new("API Settings").strong());
                    ui.add_space(4.0);

                    // API key status indicator
                    ui.horizontal(|ui| {
                        ui.label("Status:");
                        if self.weather_config.api_key_configured {
                            ui.label(
                                RichText::new("✓ API key configured")
                                    .color(Color32::from_rgb(52, 168, 83)),
                            );
                        } else {
                            ui.label(
                                RichText::new("✗ API key not configured")
                                    .color(Color32::from_rgb(234, 67, 53)),
                            );
                        }
                    });

                    ui.add_space(4.0);

                    // API key input field
                    egui::Grid::new("weather_api_key_grid")
                        .num_columns(2)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("API Key:");
                            ui.horizontal(|ui| {
                                // Password field for API key
                                let _api_key_response = ui.add(
                                    egui::TextEdit::singleline(&mut self.weather_api_key_input)
                                        .password(true)
                                        .desired_width(200.0)
                                        .hint_text("Enter your OpenWeatherMap API key"),
                                );
                            });
                            ui.end_row();
                        });

                    ui.add_space(4.0);

                    // Save and Clear buttons
                    ui.horizontal(|ui| {
                        // Save button - enabled only when there's text to save
                        let can_save = !self.weather_api_key_input.trim().is_empty();
                        if ui
                            .add_enabled(can_save, egui::Button::new("💾 Save API Key"))
                            .on_hover_text("Store the API key securely in your system's keyring")
                            .clicked()
                        {
                            // Save to keyring
                            let api_key = self.weather_api_key_input.trim().to_string();
                            match self.weather_credential_store.save_api_key(&api_key) {
                                Ok(()) => {
                                    self.weather_config.api_key_configured = true;
                                    self.weather_api_key_input.clear();
                                    self.weather_api_key_status = WeatherApiKeyStatus::Saved {
                                        timestamp: std::time::Instant::now(),
                                    };
                                    self.has_changes = true;
                                    tracing::info!("Saved weather API key to OS keyring");
                                }
                                Err(e) => {
                                    self.weather_api_key_status = WeatherApiKeyStatus::Failed {
                                        message: format!("Failed to save: {}", e),
                                        timestamp: std::time::Instant::now(),
                                    };
                                    tracing::error!("Failed to save weather API key: {}", e);
                                }
                            }
                        }

                        // Clear button - enabled only when a key is configured
                        if ui
                            .add_enabled(
                                self.weather_config.api_key_configured,
                                egui::Button::new("🗑 Clear API Key"),
                            )
                            .on_hover_text("Remove the API key from your system's keyring")
                            .clicked()
                        {
                            // Clear from keyring
                            match self.weather_credential_store.clear_api_key() {
                                Ok(()) => {
                                    self.weather_config.api_key_configured = false;
                                    self.weather_api_key_input.clear();
                                    self.weather_api_key_status = WeatherApiKeyStatus::Cleared {
                                        timestamp: std::time::Instant::now(),
                                    };
                                    self.has_changes = true;
                                    tracing::info!("Cleared weather API key from OS keyring");
                                }
                                Err(e) => {
                                    self.weather_api_key_status = WeatherApiKeyStatus::Failed {
                                        message: format!("Failed to clear: {}", e),
                                        timestamp: std::time::Instant::now(),
                                    };
                                    tracing::error!("Failed to clear weather API key: {}", e);
                                }
                            }
                        }

                        // Show status messages
                        match &self.weather_api_key_status {
                            WeatherApiKeyStatus::Idle => {}
                            WeatherApiKeyStatus::Saved { timestamp } => {
                                if timestamp.elapsed().as_secs() < 5 {
                                    ui.label(
                                        RichText::new("✓ Saved")
                                            .color(Color32::from_rgb(52, 168, 83))
                                            .small(),
                                    );
                                }
                            }
                            WeatherApiKeyStatus::Cleared { timestamp } => {
                                if timestamp.elapsed().as_secs() < 5 {
                                    ui.label(
                                        RichText::new("✓ Cleared")
                                            .color(Color32::from_rgb(52, 168, 83))
                                            .small(),
                                    );
                                }
                            }
                            WeatherApiKeyStatus::Failed { message, timestamp } => {
                                if timestamp.elapsed().as_secs() < 10 {
                                    ui.label(
                                        RichText::new(format!("✗ {}", message))
                                            .color(Color32::from_rgb(234, 67, 53))
                                            .small(),
                                    );
                                }
                            }
                        }
                    });

                    ui.add_space(8.0);

                    // Instructions and link to get API key
                    ui.group(|ui| {
                        ui.set_min_width(ui.available_width() - 8.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("📋 How to get an API key:").strong().small());
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new("1. Visit openweathermap.org and create a free account")
                                    .weak()
                                    .small(),
                            );
                            ui.label(
                                RichText::new("2. Go to 'API keys' in your account settings")
                                    .weak()
                                    .small(),
                            );
                            ui.label(
                                RichText::new("3. Copy your default key or generate a new one")
                                    .weak()
                                    .small(),
                            );
                            ui.add_space(4.0);

                            // Clickable link to OpenWeatherMap
                            if ui
                                .add(
                                    egui::Label::new(
                                        RichText::new("🔗 Open openweathermap.org")
                                            .color(Color32::from_rgb(66, 133, 244))
                                            .underline(),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_text("Open OpenWeatherMap website in your browser")
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                if let Err(e) = open::that("https://openweathermap.org/api") {
                                    tracing::warn!("Failed to open browser: {}", e);
                                }
                            }
                        });
                    });

                    ui.add_space(8.0);

                    // Refresh interval
                    ui.horizontal(|ui| {
                        ui.label("Refresh interval:");
                        let mut refresh = self.weather_config.refresh_interval_minutes as i32;
                        if ui
                            .add(
                                egui::Slider::new(&mut refresh, 10..=120)
                                    .suffix(" min"),
                            )
                            .on_hover_text("How often to fetch updated weather data")
                            .changed()
                        {
                            self.weather_config.refresh_interval_minutes = refresh as u32;
                            self.has_changes = true;
                        }
                    });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);

                    // Manual Override section
                    ui.label(RichText::new("Manual Override").strong());
                    ui.add_space(4.0);

                    // Override toggle
                    if ui
                        .checkbox(
                            &mut self.weather_config.override_enabled,
                            "Use manual weather conditions",
                        )
                        .on_hover_text("Override live weather with manually selected conditions")
                        .changed()
                    {
                        self.has_changes = true;
                    }

                    // Override controls (only shown when override is enabled)
                    ui.add_enabled_ui(self.weather_config.override_enabled, |ui| {
                        ui.add_space(4.0);

                        // Weather condition dropdown
                        ui.horizontal(|ui| {
                            ui.label("Condition:");
                            let current_condition = self.weather_config.override_condition
                                .unwrap_or(WeatherCondition::Clear);
                            let selected_text = format!(
                                "{} {}",
                                current_condition.emoji(),
                                Self::weather_condition_name(current_condition)
                            );

                            egui::ComboBox::from_id_salt("weather_condition_override")
                                .selected_text(selected_text)
                                .width(180.0)
                                .show_ui(ui, |ui| {
                                    for condition in Self::all_weather_conditions() {
                                        let label = format!(
                                            "{} {}",
                                            condition.emoji(),
                                            Self::weather_condition_name(condition)
                                        );
                                        if ui
                                            .selectable_label(
                                                self.weather_config.override_condition == Some(condition),
                                                label,
                                            )
                                            .clicked()
                                        {
                                            self.weather_config.override_condition = Some(condition);
                                            self.has_changes = true;
                                        }
                                    }
                                });
                        });

                        ui.add_space(4.0);

                        // Temperature slider
                        ui.horizontal(|ui| {
                            ui.label("Temperature:");
                            let (min_temp, max_temp, suffix) = match self.weather_config.units {
                                WeatherUnits::Metric => (-20.0, 45.0, "°C"),
                                WeatherUnits::Imperial => (-4.0, 113.0, "°F"),
                            };
                            let mut temp = self.weather_config.override_temperature
                                .unwrap_or(match self.weather_config.units {
                                    WeatherUnits::Metric => 20.0,
                                    WeatherUnits::Imperial => 68.0,
                                });
                            if ui
                                .add(
                                    egui::Slider::new(&mut temp, min_temp..=max_temp)
                                        .suffix(suffix)
                                        .step_by(1.0),
                                )
                                .changed()
                            {
                                self.weather_config.override_temperature = Some(temp);
                                self.weather_temp_override_input = format!("{:.0}", temp);
                                self.has_changes = true;
                            }
                        });

                        ui.add_space(8.0);

                        // Preview of selected weather
                        ui.group(|ui| {
                            ui.set_min_width(ui.available_width() - 8.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Preview:").weak());
                                let condition = self.weather_config.override_condition
                                    .unwrap_or(WeatherCondition::Clear);
                                let temp = self.weather_config.override_temperature
                                    .unwrap_or(match self.weather_config.units {
                                        WeatherUnits::Metric => 20.0,
                                        WeatherUnits::Imperial => 68.0,
                                    });
                                let temp_suffix = match self.weather_config.units {
                                    WeatherUnits::Metric => "°C",
                                    WeatherUnits::Imperial => "°F",
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "{}  {}  {:.0}{}",
                                        condition.emoji(),
                                        Self::weather_condition_name(condition),
                                        temp,
                                        temp_suffix
                                    ))
                                    .size(16.0),
                                );
                            });
                        });
                    });
                });
            }
        });
    }

    /// Get all weather conditions for the dropdown.
    fn all_weather_conditions() -> Vec<WeatherCondition> {
        vec![
            WeatherCondition::Clear,
            WeatherCondition::PartlyCloudy,
            WeatherCondition::Cloudy,
            WeatherCondition::Overcast,
            WeatherCondition::Fog,
            WeatherCondition::LightRain,
            WeatherCondition::Rain,
            WeatherCondition::HeavyRain,
            WeatherCondition::Thunderstorm,
            WeatherCondition::Snow,
            WeatherCondition::Sleet,
            WeatherCondition::Hail,
            WeatherCondition::Windy,
        ]
    }

    /// Get a display name for a weather condition.
    fn weather_condition_name(condition: WeatherCondition) -> &'static str {
        match condition {
            WeatherCondition::Clear => "Clear",
            WeatherCondition::PartlyCloudy => "Partly Cloudy",
            WeatherCondition::Cloudy => "Cloudy",
            WeatherCondition::Overcast => "Overcast",
            WeatherCondition::Fog => "Fog",
            WeatherCondition::LightRain => "Light Rain",
            WeatherCondition::Rain => "Rain",
            WeatherCondition::HeavyRain => "Heavy Rain",
            WeatherCondition::Thunderstorm => "Thunderstorm",
            WeatherCondition::Snow => "Snow",
            WeatherCondition::Sleet => "Sleet",
            WeatherCondition::Hail => "Hail",
            WeatherCondition::Windy => "Windy",
        }
    }

    /// Render the immersion effects section.
    /// T146: Add immersion effect toggles to settings.
    fn render_immersion_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.label(RichText::new("Immersion Effects").size(18.0).strong());
            ui.add_space(8.0);

            // Visual effects group
            ui.label(RichText::new("Visual Effects").strong());
            ui.add_space(4.0);

            // Master visual toggle
            if ui
                .checkbox(
                    &mut self.immersion_settings.visual_effects_enabled,
                    "Enable visual effects",
                )
                .on_hover_text("Effort-based visual feedback during riding")
                .changed()
            {
                self.has_changes = true;
            }

            // Sub-options (indented, disabled if master is off)
            ui.add_enabled_ui(self.immersion_settings.visual_effects_enabled, |ui| {
                ui.indent("visual_sub", |ui| {
                    if ui
                        .checkbox(
                            &mut self.immersion_settings.vignette_enabled,
                            "Vignette effect",
                        )
                        .on_hover_text("Darkening around screen edges at high effort")
                        .changed()
                    {
                        self.has_changes = true;
                    }

                    if ui
                        .checkbox(
                            &mut self.immersion_settings.color_grading_enabled,
                            "Color grading",
                        )
                        .on_hover_text("Color shifts and desaturation at extreme effort")
                        .changed()
                    {
                        self.has_changes = true;
                    }
                });
            });

            ui.add_space(12.0);

            // Audio effects group
            ui.label(RichText::new("Audio Effects").strong());
            ui.add_space(4.0);

            // Master audio toggle
            if ui
                .checkbox(
                    &mut self.immersion_settings.audio_effects_enabled,
                    "Enable audio effects",
                )
                .on_hover_text("Contextual audio feedback during riding")
                .changed()
            {
                self.has_changes = true;
            }

            // Audio volume slider
            ui.add_enabled_ui(self.immersion_settings.audio_effects_enabled, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Volume:");
                    if ui
                        .add(
                            egui::Slider::new(&mut self.immersion_settings.audio_volume, 0.0..=1.0)
                                .show_value(true)
                                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                        )
                        .changed()
                    {
                        self.has_changes = true;
                    }
                });

                ui.indent("audio_sub", |ui| {
                    // Effort sounds
                    ui.label(RichText::new("Effort Sounds").small().weak());
                    if ui
                        .checkbox(
                            &mut self.immersion_settings.breathing_sounds_enabled,
                            "Breathing sounds",
                        )
                        .on_hover_text("Heavy breathing at high effort (>75% FTP)")
                        .changed()
                    {
                        self.has_changes = true;
                    }

                    if ui
                        .checkbox(
                            &mut self.immersion_settings.heartbeat_sounds_enabled,
                            "Heartbeat sounds",
                        )
                        .on_hover_text("Heartbeat at very high effort (>95% FTP)")
                        .changed()
                    {
                        self.has_changes = true;
                    }

                    ui.add_space(4.0);

                    // Environment sounds
                    ui.label(RichText::new("Environment").small().weak());
                    if ui
                        .checkbox(
                            &mut self.immersion_settings.environment_audio_enabled,
                            "Environmental sounds",
                        )
                        .on_hover_text("Wind, rain, birds, and other ambient sounds")
                        .changed()
                    {
                        self.has_changes = true;
                    }

                    if ui
                        .checkbox(
                            &mut self.immersion_settings.cyclist_audio_enabled,
                            "Cycling sounds",
                        )
                        .on_hover_text("Tire roll and drivetrain sounds based on speed")
                        .changed()
                    {
                        self.has_changes = true;
                    }
                });
            });
        });
    }

    /// Render the audio settings section with volume controls and test sounds.
    /// Uses the AudioSettingsPanel widget from ui::settings::audio_settings.
    fn render_audio_settings_section(&mut self, ui: &mut Ui) -> Option<SettingsAction> {
        let mut result_action: Option<SettingsAction> = None;

        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Audio Settings").size(18.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.show_audio_settings {
                            "Hide"
                        } else {
                            "Show"
                        })
                        .clicked()
                    {
                        self.show_audio_settings = !self.show_audio_settings;
                    }
                });
            });

            if self.show_audio_settings {
                ui.add_space(8.0);

                // Create panel config with available voices
                let panel_config = AudioSettingsPanelConfig {
                    show_advanced: true,
                    available_voices: self.available_voices.clone(),
                    show_header: false, // We're providing our own header
                    expanded: true,
                };

                // Render the audio settings panel
                let response = AudioSettingsPanel::show(ui, &mut self.audio_config, &panel_config);

                // Handle actions from the panel
                if let Some(action) = response.action {
                    match action {
                        AudioSettingsAction::SettingsChanged(config) => {
                            self.has_changes = true;
                            result_action = Some(SettingsAction::AudioConfigChanged(config));
                        }
                        AudioSettingsAction::TestSound(test_type) => {
                            result_action = Some(SettingsAction::TestAudio(test_type));
                        }
                        AudioSettingsAction::ToggleMute => {
                            self.has_changes = true;
                            result_action = Some(SettingsAction::AudioConfigChanged(
                                self.audio_config.clone(),
                            ));
                        }
                        AudioSettingsAction::ToggleCategoryMute(_) => {
                            self.has_changes = true;
                            result_action = Some(SettingsAction::AudioConfigChanged(
                                self.audio_config.clone(),
                            ));
                        }
                    }
                } else if response.settings_changed {
                    self.has_changes = true;
                }
            }
        });

        result_action
    }

    /// Render the audio alerts settings section.
    /// T064: Add audio alert settings to settings screen.
    fn render_audio_alerts_section(&mut self, ui: &mut Ui) -> Option<SettingsAction> {
        let mut action: Option<SettingsAction> = None;
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Voice Alerts").size(18.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.show_audio_alerts {
                            "Hide"
                        } else {
                            "Show"
                        })
                        .clicked()
                    {
                        self.show_audio_alerts = !self.show_audio_alerts;
                    }
                });
            });

            ui.add_space(8.0);

            // Master voice alerts toggle
            if ui
                .checkbox(
                    &mut self.audio_alert_settings.voice_alerts_enabled,
                    "Enable voice alerts",
                )
                .on_hover_text("Spoken alerts during workouts and rides")
                .changed()
            {
                self.has_changes = true;
            }

            // Voice settings (shown when enabled)
            ui.add_enabled_ui(self.audio_alert_settings.voice_alerts_enabled, |ui| {
                ui.add_space(8.0);

                // Volume slider
                ui.horizontal(|ui| {
                    ui.label("Volume:");
                    if ui
                        .add(
                            egui::Slider::new(
                                &mut self.audio_alert_settings.voice_volume,
                                0.0..=1.0,
                            )
                            .show_value(true)
                            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                        )
                        .changed()
                    {
                        self.has_changes = true;
                    }
                });

                // Speech rate slider
                ui.horizontal(|ui| {
                    ui.label("Speech rate:");
                    if ui
                        .add(
                            egui::Slider::new(
                                &mut self.audio_alert_settings.speech_rate,
                                0.5..=2.0,
                            )
                            .show_value(true)
                            .custom_formatter(|v, _| format!("{:.1}x", v)),
                        )
                        .on_hover_text("Speed of voice alerts (1.0x = normal)")
                        .changed()
                    {
                        self.has_changes = true;
                    }
                });

                // Voice selection dropdown
                ui.horizontal(|ui| {
                    ui.label("Voice:");

                    // Get the selected voice display text
                    let selected_text =
                        if let Some(ref voice_id) = self.audio_alert_settings.preferred_voice {
                            // Find the voice name from available voices
                            self.available_voices
                                .iter()
                                .find(|v| &v.id == voice_id)
                                .map(|v| format!("{} ({})", v.name, v.language))
                                .unwrap_or_else(|| voice_id.clone())
                        } else {
                            // Find the default voice
                            self.available_voices
                                .iter()
                                .find(|v| v.is_default)
                                .map(|v| format!("{} ({})", v.name, v.language))
                                .unwrap_or_else(|| "System Default".to_string())
                        };

                    egui::ComboBox::from_id_salt("voice_selection")
                        .selected_text(&selected_text)
                        .width(250.0)
                        .show_ui(ui, |ui| {
                            // System Default option (clears preferred_voice)
                            if ui
                                .selectable_label(
                                    self.audio_alert_settings.preferred_voice.is_none(),
                                    "System Default",
                                )
                                .clicked()
                            {
                                self.audio_alert_settings.preferred_voice = None;
                                self.has_changes = true;
                            }

                            ui.separator();

                            // Available voices
                            for voice in &self.available_voices {
                                let is_selected = self
                                    .audio_alert_settings
                                    .preferred_voice
                                    .as_ref()
                                    .map(|id| id == &voice.id)
                                    .unwrap_or(false);

                                let label = format!("{} ({})", voice.name, voice.language);
                                if ui.selectable_label(is_selected, &label).clicked() {
                                    self.audio_alert_settings.preferred_voice =
                                        Some(voice.id.clone());
                                    self.has_changes = true;
                                }
                            }
                        });

                    // Show hint if no voices available
                    if self.available_voices.is_empty() {
                        ui.label(RichText::new("(Loading voices...)").weak().italics());
                    }

                    // Test/Preview button
                    ui.add_space(8.0);
                    if ui
                        .button("🔊 Test")
                        .on_hover_text("Preview how the selected voice sounds")
                        .clicked()
                    {
                        action = Some(SettingsAction::TestVoice(TestVoiceSettings {
                            voice_id: self.audio_alert_settings.preferred_voice.clone(),
                            volume: self.audio_alert_settings.voice_volume,
                            rate: self.audio_alert_settings.speech_rate,
                        }));
                    }
                });

                if self.show_audio_alerts {
                    ui.add_space(12.0);

                    // Alert categories
                    ui.label(RichText::new("Alert Categories").strong());
                    ui.add_space(4.0);

                    // Workout alerts
                    ui.indent("audio_alerts_sub", |ui| {
                        if ui
                            .checkbox(
                                &mut self.audio_alert_settings.workout_alerts_enabled,
                                "Workout alerts",
                            )
                            .on_hover_text("Start, interval changes, countdown, complete")
                            .changed()
                        {
                            self.has_changes = true;
                        }

                        // Countdown threshold
                        ui.add_enabled_ui(self.audio_alert_settings.workout_alerts_enabled, |ui| {
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                ui.label("Countdown from:");
                                if ui
                                    .add(
                                        egui::Slider::new(
                                            &mut self.audio_alert_settings.countdown_threshold_secs,
                                            3..=30,
                                        )
                                        .suffix("s"),
                                    )
                                    .changed()
                                {
                                    self.has_changes = true;
                                }
                            });
                        });

                        if ui
                            .checkbox(
                                &mut self.audio_alert_settings.zone_alerts_enabled,
                                "Zone change alerts",
                            )
                            .on_hover_text("Power zone and heart rate zone changes")
                            .changed()
                        {
                            self.has_changes = true;
                        }

                        // Zone debounce
                        ui.add_enabled_ui(self.audio_alert_settings.zone_alerts_enabled, |ui| {
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                ui.label("Minimum interval:");
                                if ui
                                    .add(
                                        egui::Slider::new(
                                            &mut self.audio_alert_settings.zone_debounce_secs,
                                            1..=30,
                                        )
                                        .suffix("s"),
                                    )
                                    .on_hover_text("Prevent rapid zone change announcements")
                                    .changed()
                                {
                                    self.has_changes = true;
                                }
                            });
                        });

                        if ui
                            .checkbox(
                                &mut self.audio_alert_settings.sensor_alerts_enabled,
                                "Sensor alerts",
                            )
                            .on_hover_text("Connection, disconnection, low battery")
                            .changed()
                        {
                            self.has_changes = true;
                        }

                        if ui
                            .checkbox(
                                &mut self.audio_alert_settings.achievement_alerts_enabled,
                                "Achievement alerts",
                            )
                            .on_hover_text("Personal records, milestones, achievements")
                            .changed()
                        {
                            self.has_changes = true;
                        }
                    });

                    // Per-alert-type voice/sound configuration
                    ui.add_space(12.0);
                    ui.label(RichText::new("Voice vs. Sound per Alert Type").strong());
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Customize which alerts use voice announcements vs. sound effects",
                        )
                        .size(12.0)
                        .color(Color32::GRAY),
                    );
                    ui.add_space(8.0);

                    // Group alerts by category for better organization
                    self.render_alert_type_configs(ui);
                }
            });
        });
        action
    }

    /// Render per-alert-type voice/sound configuration grid
    fn render_alert_type_configs(&mut self, ui: &mut Ui) {
        // Get all configurable alert types grouped by category
        let alert_types = AudioAlertSettings::configurable_alert_types();

        // Create a grid with alert name, voice toggle, and sound toggle
        egui::Grid::new("alert_type_configs_grid")
            .num_columns(3)
            .spacing([12.0, 6.0])
            .striped(true)
            .show(ui, |ui| {
                // Header row
                ui.label(RichText::new("Alert Type").strong());
                ui.label(RichText::new("🗣️ Voice").strong());
                ui.label(RichText::new("🔔 Sound").strong());
                ui.end_row();

                let mut current_category: Option<AlertCategory> = None;

                for alert_type in alert_types {
                    // Show category separator when category changes
                    let category = alert_type.category();
                    if current_category != Some(category) {
                        current_category = Some(category);
                        // Add category header
                        ui.add_space(4.0);
                        ui.end_row();
                        ui.label(
                            RichText::new(category.display_name())
                                .size(12.0)
                                .color(Color32::from_rgb(100, 149, 237)), // Cornflower blue
                        );
                        ui.label("");
                        ui.label("");
                        ui.end_row();
                    }

                    // Get or create config for this alert type
                    let mut config = self
                        .audio_alert_settings
                        .alert_type_configs
                        .get(&alert_type)
                        .cloned()
                        .unwrap_or_default();

                    // Alert name
                    ui.label(format!("  {}", alert_type.display_name()));

                    // Voice toggle
                    let voice_response = ui.checkbox(&mut config.use_voice, "");
                    if voice_response.changed() {
                        self.has_changes = true;
                        self.audio_alert_settings
                            .alert_type_configs
                            .insert(alert_type, config.clone());
                    }

                    // Sound toggle
                    let sound_response = ui.checkbox(&mut config.play_sound, "");
                    if sound_response.changed() {
                        self.has_changes = true;
                        self.audio_alert_settings
                            .alert_type_configs
                            .insert(alert_type, config);
                    }

                    ui.end_row();
                }
            });
    }

    /// Render the incline/slope mode settings section.
    /// T042: Update settings UI for incline mode.
    fn render_incline_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.label(RichText::new("Incline/Slope Mode").size(18.0).strong());
            ui.add_space(8.0);

            // Master enable toggle
            if ui
                .checkbox(
                    &mut self.incline_config.enabled,
                    "Enable incline simulation",
                )
                .on_hover_text("Simulate gradient resistance on compatible smart trainers")
                .changed()
            {
                self.has_changes = true;
            }

            // Sub-options (indented, disabled if master is off)
            ui.add_enabled_ui(self.incline_config.enabled, |ui| {
                ui.add_space(8.0);

                // Intensity slider
                ui.horizontal(|ui| {
                    ui.label("Intensity:");
                    if ui
                        .add(
                            egui::Slider::new(&mut self.incline_config.intensity, 0.5..=1.5)
                                .show_value(true)
                                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                        )
                        .on_hover_text("Scale gradient effect (50% = half, 150% = enhanced)")
                        .changed()
                    {
                        self.has_changes = true;
                    }
                });

                ui.add_space(8.0);

                // Weight settings
                ui.label(RichText::new("Weight Settings").strong());
                ui.add_space(4.0);

                egui::Grid::new("incline_weight_grid")
                    .num_columns(2)
                    .spacing([16.0, 8.0])
                    .show(ui, |ui| {
                        // Rider weight
                        ui.label("Rider weight (kg):");
                        let rider_response = ui.add(
                            egui::TextEdit::singleline(&mut self.incline_rider_weight_input)
                                .desired_width(80.0),
                        );
                        if rider_response.changed() {
                            self.has_changes = true;
                            if let Ok(weight) = self.incline_rider_weight_input.parse::<f32>() {
                                if (30.0..=200.0).contains(&weight) {
                                    self.incline_config.rider_weight_kg = weight;
                                }
                            }
                        }
                        ui.end_row();

                        // Bike weight
                        ui.label("Bike weight (kg):");
                        let bike_response = ui.add(
                            egui::TextEdit::singleline(&mut self.incline_bike_weight_input)
                                .desired_width(80.0),
                        );
                        if bike_response.changed() {
                            self.has_changes = true;
                            if let Ok(weight) = self.incline_bike_weight_input.parse::<f32>() {
                                if (5.0..=30.0).contains(&weight) {
                                    self.incline_config.bike_weight_kg = weight;
                                }
                            }
                        }
                        ui.end_row();
                    });

                ui.add_space(8.0);

                // Gradient limits
                ui.label(RichText::new("Gradient Limits").strong());
                ui.add_space(4.0);

                egui::Grid::new("incline_limits_grid")
                    .num_columns(2)
                    .spacing([16.0, 8.0])
                    .show(ui, |ui| {
                        // Max gradient
                        ui.label("Maximum gradient (%):");
                        if ui
                            .add(
                                egui::Slider::new(
                                    &mut self.incline_config.max_gradient,
                                    5.0..=25.0,
                                )
                                .show_value(true)
                                .suffix("%"),
                            )
                            .on_hover_text("Maximum uphill gradient to simulate")
                            .changed()
                        {
                            self.has_changes = true;
                        }
                        ui.end_row();

                        // Min gradient (downhill)
                        ui.label("Minimum gradient (%):");
                        if ui
                            .add(
                                egui::Slider::new(
                                    &mut self.incline_config.min_gradient,
                                    -15.0..=0.0,
                                )
                                .show_value(true)
                                .suffix("%"),
                            )
                            .on_hover_text("Maximum downhill gradient (negative)")
                            .changed()
                        {
                            self.has_changes = true;
                        }
                        ui.end_row();
                    });

                ui.add_space(8.0);

                // Advanced settings
                ui.label(RichText::new("Advanced").strong());
                ui.add_space(4.0);

                // Smoothing duration
                ui.horizontal(|ui| {
                    ui.label("Smoothing:");
                    let mut smoothing_sec =
                        self.incline_config.smoothing_duration_ms as f32 / 1000.0;
                    if ui
                        .add(
                            egui::Slider::new(&mut smoothing_sec, 0.5..=5.0)
                                .show_value(true)
                                .suffix("s"),
                        )
                        .on_hover_text("Transition time between gradient changes")
                        .changed()
                    {
                        self.incline_config.smoothing_duration_ms = (smoothing_sec * 1000.0) as u32;
                        self.has_changes = true;
                    }
                });

                // Enable downhill toggle
                if ui
                    .checkbox(
                        &mut self.incline_config.enable_downhill,
                        "Enable downhill simulation",
                    )
                    .on_hover_text("Reduce resistance on descents (trainer support required)")
                    .changed()
                {
                    self.has_changes = true;
                }
            });
        });
    }

    /// Render the MQTT settings section.
    /// T072: Add MQTT settings to settings screen.
    fn render_mqtt_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Smart Home (MQTT)").size(18.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.show_mqtt { "Hide" } else { "Show" })
                        .clicked()
                    {
                        self.show_mqtt = !self.show_mqtt;
                    }
                });
            });

            ui.add_space(8.0);

            // Master MQTT toggle
            if ui
                .checkbox(&mut self.mqtt_config.enabled, "Enable MQTT integration")
                .on_hover_text("Connect to MQTT broker for smart home integration")
                .changed()
            {
                self.has_changes = true;
            }

            if self.show_mqtt {
                ui.add_enabled_ui(self.mqtt_config.enabled, |ui| {
                    ui.add_space(8.0);

                    // Broker settings
                    ui.label(RichText::new("Broker Settings").strong());
                    ui.add_space(4.0);

                    egui::Grid::new("mqtt_broker_grid")
                        .num_columns(2)
                        .spacing([16.0, 8.0])
                        .show(ui, |ui| {
                            // Broker host
                            ui.label("Broker host:");
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.mqtt_config.broker_host)
                                        .desired_width(200.0),
                                )
                                .on_hover_text("MQTT broker hostname or IP address")
                                .changed()
                            {
                                self.has_changes = true;
                            }
                            ui.end_row();

                            // Broker port
                            ui.label("Port:");
                            let port_response = ui.add(
                                egui::TextEdit::singleline(&mut self.mqtt_port_input)
                                    .desired_width(80.0),
                            );
                            if port_response.changed() {
                                if let Ok(port) = self.mqtt_port_input.parse::<u16>() {
                                    self.mqtt_config.broker_port = port;
                                    self.has_changes = true;
                                }
                            }
                            ui.end_row();

                            // Username
                            ui.label("Username:");
                            let mut username_str =
                                self.mqtt_config.username.clone().unwrap_or_default();
                            let username_response = ui
                                .add(
                                    egui::TextEdit::singleline(&mut username_str)
                                        .desired_width(150.0),
                                )
                                .on_hover_text("Leave empty for anonymous connection");
                            if username_response.changed() {
                                // When username changes, clear the password input
                                // User will need to re-enter password for new username
                                self.mqtt_password_input.clear();
                                self.mqtt_config.username = if username_str.is_empty() {
                                    None
                                } else {
                                    Some(username_str)
                                };
                                self.has_changes = true;
                            }
                            ui.end_row();

                            // Password (only show if username is set)
                            if self.mqtt_config.username.as_ref().is_some_and(|u| !u.is_empty()) {
                                ui.label("Password:");
                                let password_response = ui
                                    .add(
                                        egui::TextEdit::singleline(&mut self.mqtt_password_input)
                                            .password(true)
                                            .desired_width(150.0),
                                    )
                                    .on_hover_text("Password stored securely in OS keyring");
                                if password_response.lost_focus() && password_response.changed() {
                                    // Save password to keyring when user finishes editing
                                    if let Some(username) = &self.mqtt_config.username {
                                        if !self.mqtt_password_input.is_empty() {
                                            match self.mqtt_credential_store.store_password(
                                                username,
                                                &self.mqtt_config.broker_host,
                                                &self.mqtt_password_input,
                                            ) {
                                                Ok(()) => {
                                                    tracing::info!(
                                                        "Saved MQTT password for {}@{} to OS keyring",
                                                        username,
                                                        self.mqtt_config.broker_host
                                                    );
                                                }
                                                Err(e) => {
                                                    tracing::error!(
                                                        "Failed to save MQTT password to keyring: {}",
                                                        e
                                                    );
                                                }
                                            }
                                        } else {
                                            // Empty password - delete from keyring
                                            let _ = self.mqtt_credential_store.delete_password(
                                                username,
                                                &self.mqtt_config.broker_host,
                                            );
                                        }
                                    }
                                    self.has_changes = true;
                                }
                                ui.end_row();
                            }
                        });

                    ui.add_space(8.0);

                    // Security settings
                    ui.label(RichText::new("Security").strong());
                    ui.add_space(4.0);

                    // TLS toggle
                    if ui
                        .checkbox(&mut self.mqtt_config.use_tls, "Use TLS/SSL")
                        .on_hover_text("Enable encrypted connection (port 8883)")
                        .changed()
                    {
                        // Auto-update port when TLS changes
                        if self.mqtt_config.use_tls && self.mqtt_config.broker_port == 1883 {
                            self.mqtt_config.broker_port = 8883;
                            self.mqtt_port_input = "8883".to_string();
                        } else if !self.mqtt_config.use_tls && self.mqtt_config.broker_port == 8883
                        {
                            self.mqtt_config.broker_port = 1883;
                            self.mqtt_port_input = "1883".to_string();
                        }
                        self.has_changes = true;
                    }

                    ui.add_space(8.0);

                    // Connection settings
                    ui.label(RichText::new("Connection").strong());
                    ui.add_space(4.0);

                    egui::Grid::new("mqtt_connection_grid")
                        .num_columns(2)
                        .spacing([16.0, 8.0])
                        .show(ui, |ui| {
                            // Reconnect interval
                            ui.label("Reconnect interval:");
                            let mut reconnect = self.mqtt_config.reconnect_interval_secs as i32;
                            if ui
                                .add(egui::Slider::new(&mut reconnect, 1..=60).suffix("s"))
                                .changed()
                            {
                                self.mqtt_config.reconnect_interval_secs = reconnect as u32;
                                self.has_changes = true;
                            }
                            ui.end_row();

                            // Keep-alive
                            ui.label("Keep-alive:");
                            let mut keep_alive = self.mqtt_config.keep_alive_secs as i32;
                            if ui
                                .add(egui::Slider::new(&mut keep_alive, 10..=300).suffix("s"))
                                .changed()
                            {
                                self.mqtt_config.keep_alive_secs = keep_alive as u16;
                                self.has_changes = true;
                            }
                            ui.end_row();
                        });

                    ui.add_space(8.0);

                    // Test connection button and status
                    ui.horizontal(|ui| {
                        // Determine if we can test (not already testing)
                        let is_testing = matches!(self.mqtt_test_status, MqttTestStatus::Testing);

                        // Button - disabled while testing
                        let button_text = if is_testing {
                            "Testing..."
                        } else {
                            "Test Connection"
                        };

                        let button = egui::Button::new(button_text);
                        let button_response = ui.add_enabled(!is_testing, button)
                            .on_hover_text("Test MQTT broker connection");

                        if button_response.clicked() && !is_testing {
                            self.mqtt_test_requested = true;
                        }

                        // Show status indicator/message
                        ui.add_space(8.0);
                        match &self.mqtt_test_status {
                            MqttTestStatus::Idle => {
                                // No message
                            }
                            MqttTestStatus::Testing => {
                                ui.spinner();
                                ui.label(RichText::new("Connecting...").weak());
                            }
                            MqttTestStatus::Success { message, timestamp } => {
                                // Show success for 10 seconds, then fade
                                let elapsed = timestamp.elapsed().as_secs();
                                if elapsed < 10 {
                                    ui.label(RichText::new("✓").color(Color32::from_rgb(52, 168, 83)));
                                    ui.label(RichText::new(message).color(Color32::from_rgb(52, 168, 83)).small());
                                }
                            }
                            MqttTestStatus::Failed { message, timestamp } => {
                                // Show failure for 30 seconds
                                let elapsed = timestamp.elapsed().as_secs();
                                if elapsed < 30 {
                                    ui.label(RichText::new("✗").color(Color32::from_rgb(234, 67, 53)));
                                    ui.label(RichText::new(message).color(Color32::from_rgb(234, 67, 53)).small());
                                }
                            }
                        }
                    });
                });
            }
        });
    }

    /// Render the fan profile configuration section.
    /// T073: Add fan profile configuration UI.
    fn render_fan_profiles_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Smart Fan Control").size(18.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.show_fan_profiles {
                            "Hide"
                        } else {
                            "Show"
                        })
                        .clicked()
                    {
                        self.show_fan_profiles = !self.show_fan_profiles;
                    }
                });
            });

            ui.add_space(8.0);

            // Show MQTT requirement if not enabled
            if !self.mqtt_config.enabled {
                ui.label(
                    RichText::new("Enable MQTT integration above to use smart fan control")
                        .weak()
                        .italics(),
                );
                return;
            }

            if self.show_fan_profiles {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Fan profiles automatically adjust fan speed based on your training zone.",
                    )
                    .weak()
                    .small(),
                );

                ui.add_space(8.0);

                // List existing profiles
                let mut remove_idx = None;
                let profiles_len = self.fan_profiles.len();

                for (idx, profile) in self.fan_profiles.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        // Profile name (editable)
                        ui.label(RichText::new(&profile.name).strong());

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            // Remove button (only if more than one profile)
                            if profiles_len > 1
                                && ui
                                    .small_button("✕")
                                    .on_hover_text("Remove profile")
                                    .clicked()
                            {
                                remove_idx = Some(idx);
                            }

                            // Edit button
                            let editing = self.editing_fan_profile == Some(idx);
                            if ui
                                .small_button(if editing { "Done" } else { "Edit" })
                                .clicked()
                            {
                                self.editing_fan_profile = if editing { None } else { Some(idx) };
                            }
                        });
                    });

                    // Show expanded editor if editing this profile
                    if self.editing_fan_profile == Some(idx) {
                        ui.indent("fan_profile_editor", |ui| {
                            // Profile name
                            ui.horizontal(|ui| {
                                ui.label("Name:");
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut profile.name)
                                            .desired_width(150.0),
                                    )
                                    .changed()
                                {
                                    self.has_changes = true;
                                }
                            });

                            // MQTT topic
                            ui.horizontal(|ui| {
                                ui.label("MQTT topic:");
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut profile.mqtt_topic)
                                            .desired_width(250.0),
                                    )
                                    .on_hover_text("e.g., home/fan/living_room")
                                    .changed()
                                {
                                    self.has_changes = true;
                                }
                            });

                            // Use /set suffix
                            if ui
                                .checkbox(&mut profile.use_set_suffix, "Append /set to topic")
                                .on_hover_text("Common for Home Assistant MQTT topics")
                                .changed()
                            {
                                self.has_changes = true;
                            }

                            // Payload format
                            ui.horizontal(|ui| {
                                ui.label("Payload format:");
                                egui::ComboBox::from_id_salt(format!("payload_fmt_{}", idx))
                                    .selected_text(match profile.payload_format {
                                        PayloadFormat::SpeedOnly => "Speed only",
                                        PayloadFormat::JsonSpeed => "JSON {speed}",
                                        PayloadFormat::JsonSpeedOnOff => "JSON {speed, on}",
                                        PayloadFormat::Percentage => "Percentage",
                                    })
                                    .show_ui(ui, |ui| {
                                        if ui
                                            .selectable_value(
                                                &mut profile.payload_format,
                                                PayloadFormat::SpeedOnly,
                                                "Speed only (e.g., 75)",
                                            )
                                            .clicked()
                                        {
                                            self.has_changes = true;
                                        }
                                        if ui
                                            .selectable_value(
                                                &mut profile.payload_format,
                                                PayloadFormat::JsonSpeed,
                                                "JSON {speed} (e.g., {\"speed\": 75})",
                                            )
                                            .clicked()
                                        {
                                            self.has_changes = true;
                                        }
                                        if ui
                                            .selectable_value(
                                                &mut profile.payload_format,
                                                PayloadFormat::JsonSpeedOnOff,
                                                "JSON {speed, on}",
                                            )
                                            .clicked()
                                        {
                                            self.has_changes = true;
                                        }
                                        if ui
                                            .selectable_value(
                                                &mut profile.payload_format,
                                                PayloadFormat::Percentage,
                                                "Percentage (e.g., 75%)",
                                            )
                                            .clicked()
                                        {
                                            self.has_changes = true;
                                        }
                                    });
                            });

                            // Use power zones or HR zones
                            if ui
                                .checkbox(&mut profile.use_power_zones, "Use power zones")
                                .on_hover_text(
                                    "Use power zones (checked) or heart rate zones (unchecked)",
                                )
                                .changed()
                            {
                                self.has_changes = true;
                            }

                            // Change delay
                            ui.horizontal(|ui| {
                                ui.label("Change delay:");
                                let mut delay = profile.change_delay_secs as i32;
                                if ui
                                    .add(egui::Slider::new(&mut delay, 0..=30).suffix("s"))
                                    .on_hover_text("Minimum time between speed changes")
                                    .changed()
                                {
                                    profile.change_delay_secs = delay as u8;
                                    self.has_changes = true;
                                }
                            });

                            ui.add_space(8.0);

                            // Zone to speed mapping
                            ui.label(RichText::new("Zone-to-Speed Mapping").strong());
                            ui.add_space(4.0);

                            egui::Grid::new(format!("zone_speed_grid_{}", idx))
                                .num_columns(8)
                                .spacing([8.0, 4.0])
                                .show(ui, |ui| {
                                    // Header row
                                    for z in 1..=7 {
                                        ui.label(RichText::new(format!("Z{}", z)).small());
                                    }
                                    ui.end_row();

                                    // Speed sliders row
                                    for z in 0..7 {
                                        let mut speed = profile.zone_speeds[z] as i32;
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut speed)
                                                    .speed(1.0)
                                                    .range(0..=100)
                                                    .suffix("%"),
                                            )
                                            .changed()
                                        {
                                            profile.zone_speeds[z] = speed as u8;
                                            self.has_changes = true;
                                        }
                                    }
                                    ui.end_row();
                                });

                            ui.add_space(4.0);

                            // Quick presets
                            ui.horizontal(|ui| {
                                ui.label("Presets:");
                                if ui
                                    .small_button("Off → Full")
                                    .on_hover_text("Zone 1 = off, Zone 7 = 100%")
                                    .clicked()
                                {
                                    profile.zone_speeds = [0, 20, 40, 60, 80, 90, 100];
                                    self.has_changes = true;
                                }
                                if ui
                                    .small_button("Gradual")
                                    .on_hover_text("Gradual increase")
                                    .clicked()
                                {
                                    profile.zone_speeds = [10, 25, 40, 55, 70, 85, 100];
                                    self.has_changes = true;
                                }
                                if ui
                                    .small_button("Threshold Only")
                                    .on_hover_text("Fan on only at high zones")
                                    .clicked()
                                {
                                    profile.zone_speeds = [0, 0, 0, 25, 50, 75, 100];
                                    self.has_changes = true;
                                }
                            });

                            ui.add_space(8.0);

                            // Test fan button
                            ui.horizontal(|ui| {
                                // Determine if we can test (not already testing)
                                let is_testing =
                                    matches!(self.fan_test_status, FanTestStatus::Testing { .. });

                                // Button - disabled while testing
                                let button_text =
                                    if is_testing { "Testing..." } else { "Test Fan" };

                                let button = egui::Button::new(button_text);
                                let button_response =
                                    ui.add_enabled(!is_testing, button).on_hover_text(
                                        "Cycle through fan speeds to verify configuration",
                                    );

                                if button_response.clicked() && !is_testing {
                                    // Store the request to be processed in show()
                                    self.fan_test_requested = Some((
                                        profile.id,
                                        self.mqtt_config.clone(),
                                        profile.clone(),
                                    ));
                                }

                                // Show status indicator/message
                                ui.add_space(8.0);
                                match &self.fan_test_status {
                                    FanTestStatus::Idle => {
                                        // No message
                                    }
                                    FanTestStatus::Testing {
                                        current_speed,
                                        profile_name,
                                    } => {
                                        ui.spinner();
                                        ui.label(
                                            RichText::new(format!(
                                                "Testing {} at {}%...",
                                                profile_name, current_speed
                                            ))
                                            .weak(),
                                        );
                                    }
                                    FanTestStatus::Success { message, timestamp } => {
                                        // Show success for 10 seconds, then fade
                                        let elapsed = timestamp.elapsed().as_secs();
                                        if elapsed < 10 {
                                            ui.label(
                                                RichText::new("✓")
                                                    .color(Color32::from_rgb(52, 168, 83)),
                                            );
                                            ui.label(
                                                RichText::new(message)
                                                    .color(Color32::from_rgb(52, 168, 83))
                                                    .small(),
                                            );
                                        }
                                    }
                                    FanTestStatus::Failed { message, timestamp } => {
                                        // Show failure for 30 seconds
                                        let elapsed = timestamp.elapsed().as_secs();
                                        if elapsed < 30 {
                                            ui.label(
                                                RichText::new("✗")
                                                    .color(Color32::from_rgb(234, 67, 53)),
                                            );
                                            ui.label(
                                                RichText::new(message)
                                                    .color(Color32::from_rgb(234, 67, 53))
                                                    .small(),
                                            );
                                        }
                                    }
                                }
                            });
                        });
                    }

                    ui.separator();
                }

                // Handle removal
                if let Some(idx) = remove_idx {
                    self.fan_profiles.remove(idx);
                    self.has_changes = true;
                    if self.editing_fan_profile == Some(idx) {
                        self.editing_fan_profile = None;
                    }
                }

                ui.add_space(8.0);

                // Add new profile button
                if ui.button("+ Add Fan Profile").clicked() {
                    let new_profile = FanProfile {
                        id: Uuid::new_v4(),
                        name: format!("Fan {}", self.fan_profiles.len() + 1),
                        mqtt_topic: "home/fan/new".to_string(),
                        ..FanProfile::default()
                    };
                    self.fan_profiles.push(new_profile);
                    self.editing_fan_profile = Some(self.fan_profiles.len() - 1);
                    self.has_changes = true;
                }
            }
        });
    }

    /// Render the platform sync settings section.
    /// T109: Add platform connection UI for Strava/Garmin.
    fn render_sync_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Fitness Platform Sync").size(18.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.show_sync { "Hide" } else { "Show" })
                        .clicked()
                    {
                        self.show_sync = !self.show_sync;
                    }
                });
            });

            ui.add_space(8.0);
            ui.label(
                RichText::new("Connect to fitness platforms to automatically sync your rides")
                    .weak()
                    .size(12.0),
            );

            if self.show_sync {
                ui.add_space(12.0);

                // Platform list
                let platforms = [
                    SyncPlatform::Strava,
                    SyncPlatform::GarminConnect,
                    SyncPlatform::TrainingPeaks,
                    SyncPlatform::IntervalsIcu,
                ];

                // T022: Track if we need to navigate to a settings screen
                let mut navigate_to_strava = false;
                let mut navigate_to_trainingpeaks = false;
                let mut navigate_to_garmin = false;

                for platform in platforms {
                    // Get values before closure to avoid borrow conflicts
                    let auto_sync_val = self
                        .sync_config
                        .platforms
                        .get(&platform)
                        .map(|c| c.auto_sync)
                        .unwrap_or(false);
                    let is_connected = self
                        .platform_states
                        .iter()
                        .find(|(p, _)| *p == platform)
                        .map(|(_, connected)| *connected)
                        .unwrap_or(false);

                    // T022: Check if this platform has a dedicated settings screen
                    let has_settings_screen = matches!(
                        platform,
                        SyncPlatform::Strava
                            | SyncPlatform::GarminConnect
                            | SyncPlatform::TrainingPeaks
                    );

                    ui.horizontal(|ui| {
                        // Platform name with icon
                        let (icon, icon_color) = match platform {
                            SyncPlatform::Strava => ("", Color32::from_rgb(252, 82, 0)),
                            SyncPlatform::GarminConnect => ("", Color32::from_rgb(0, 135, 200)),
                            SyncPlatform::TrainingPeaks => ("", Color32::from_rgb(0, 128, 128)), // TrainingPeaks teal
                            SyncPlatform::IntervalsIcu => ("", Color32::from_rgb(255, 193, 7)),
                            #[cfg(target_os = "macos")]
                            SyncPlatform::HealthKit => ("", Color32::from_rgb(255, 59, 48)),
                        };

                        ui.label(RichText::new(icon).color(icon_color));
                        ui.label(RichText::new(platform.display_name()).size(14.0).strong());

                        // T022: Connection status indicator
                        if is_connected {
                            ui.label(
                                RichText::new("●")
                                    .color(Color32::from_rgb(52, 168, 83))
                                    .size(10.0),
                            );
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            // T022: For platforms with settings screens, show Settings button
                            if has_settings_screen {
                                let settings_tooltip = format!(
                                    "Configure {} settings{}",
                                    platform.display_name(),
                                    if !is_connected { " and connect" } else { "" }
                                );
                                if ui
                                    .button("Settings →")
                                    .on_hover_text(settings_tooltip)
                                    .clicked()
                                {
                                    match platform {
                                        SyncPlatform::Strava => navigate_to_strava = true,
                                        SyncPlatform::GarminConnect => navigate_to_garmin = true,
                                        SyncPlatform::TrainingPeaks => {
                                            navigate_to_trainingpeaks = true
                                        }
                                        _ => {}
                                    }
                                }

                                // Connection status text
                                if is_connected {
                                    ui.label(
                                        RichText::new("Connected")
                                            .color(Color32::from_rgb(52, 168, 83)),
                                    );
                                } else {
                                    ui.label(RichText::new("Not connected").weak());
                                }
                            } else {
                                // For other platforms, use inline connect/disconnect
                                if is_connected {
                                    ui.label(
                                        RichText::new("Connected")
                                            .color(Color32::from_rgb(52, 168, 83)),
                                    );
                                    if ui
                                        .small_button("Disconnect")
                                        .on_hover_text("Remove authorization")
                                        .clicked()
                                    {
                                        // Mark for disconnect
                                        if let Some((_, connected)) = self
                                            .platform_states
                                            .iter_mut()
                                            .find(|(p, _)| *p == platform)
                                        {
                                            *connected = false;
                                        }
                                        self.has_changes = true;
                                    }
                                } else if ui
                                    .button("Connect")
                                    .on_hover_text(format!(
                                        "Connect to {}",
                                        platform.display_name()
                                    ))
                                    .clicked()
                                {
                                    tracing::info!("Connect to {:?}", platform);
                                }

                                // Auto-sync checkbox
                                if is_connected {
                                    let mut auto_sync = auto_sync_val;
                                    if ui
                                        .checkbox(&mut auto_sync, "Auto-sync")
                                        .on_hover_text("Automatically sync rides after completion")
                                        .changed()
                                    {
                                        if let Some(config) =
                                            self.sync_config.platforms.get_mut(&platform)
                                        {
                                            config.auto_sync = auto_sync;
                                        }
                                        self.has_changes = true;
                                    }
                                }
                            }
                        });
                    });

                    ui.add_space(8.0);
                }

                // T022: Handle navigation after the loop (to avoid borrow conflicts)
                if navigate_to_strava {
                    self.pending_navigation = Some(SettingsAction::NavigateToStravaSettings);
                } else if navigate_to_garmin {
                    self.pending_navigation = Some(SettingsAction::NavigateToGarminSettings);
                } else if navigate_to_trainingpeaks {
                    self.pending_navigation = Some(SettingsAction::NavigateToTrainingPeaksSettings);
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                ui.label(
                    RichText::new(
                        "Note: Connecting opens your browser for secure OAuth authorization.",
                    )
                    .weak()
                    .small(),
                );
            }
        });
    }

    /// Set sync configuration.
    /// T109: Sync settings management.
    pub fn set_sync_config(&mut self, config: SyncConfig) {
        self.sync_config = config;
    }

    /// Get current sync configuration.
    pub fn get_sync_config(&self) -> &SyncConfig {
        &self.sync_config
    }

    /// Update platform connected state.
    pub fn set_platform_connected(&mut self, platform: SyncPlatform, connected: bool) {
        if let Some((_, state)) = self
            .platform_states
            .iter_mut()
            .find(|(p, _)| *p == platform)
        {
            *state = connected;
        } else {
            self.platform_states.push((platform, connected));
        }
    }

    /// Get connected platforms.
    pub fn get_connected_platforms(&self) -> Vec<SyncPlatform> {
        self.platform_states
            .iter()
            .filter_map(|(p, connected)| if *connected { Some(*p) } else { None })
            .collect()
    }

    /// Validate the current profile.
    fn validate(&mut self) -> bool {
        // Validate FTP
        if let Ok(ftp) = self.ftp_input.parse::<u16>() {
            if !UserProfile::validate_ftp(ftp) {
                self.error_message = Some("FTP must be between 50 and 600 watts".to_string());
                return false;
            }
        } else {
            self.error_message = Some("Invalid FTP value".to_string());
            return false;
        }

        // Validate weight
        if let Ok(weight) = self.weight_input.parse::<f32>() {
            if !UserProfile::validate_weight(weight) {
                self.error_message = Some("Weight must be between 30 and 200 kg".to_string());
                return false;
            }
        } else {
            self.error_message = Some("Invalid weight value".to_string());
            return false;
        }

        // Validate height (optional)
        if !self.height_input.is_empty() {
            if let Ok(height) = self.height_input.parse::<u16>() {
                if !(100..=250).contains(&height) {
                    self.error_message = Some("Height must be between 100 and 250 cm".to_string());
                    return false;
                }
            } else {
                self.error_message = Some("Invalid height value".to_string());
                return false;
            }
        }

        // Validate max HR (optional)
        if !self.max_hr_input.is_empty() {
            if let Ok(hr) = self.max_hr_input.parse::<u8>() {
                if !(100..=220).contains(&hr) {
                    self.error_message = Some("Max HR must be between 100 and 220 bpm".to_string());
                    return false;
                }
            } else {
                self.error_message = Some("Invalid max HR value".to_string());
                return false;
            }
        }

        // Validate resting HR (optional)
        if !self.resting_hr_input.is_empty() {
            if let Ok(hr) = self.resting_hr_input.parse::<u8>() {
                if !(30..=100).contains(&hr) {
                    self.error_message =
                        Some("Resting HR must be between 30 and 100 bpm".to_string());
                    return false;
                }
            } else {
                self.error_message = Some("Invalid resting HR value".to_string());
                return false;
            }
        }

        // Validate name
        if self.profile.name.trim().is_empty() {
            self.error_message = Some("Name cannot be empty".to_string());
            return false;
        }

        self.error_message = None;
        true
    }

    /// Get the edited profile.
    pub fn get_profile(&self) -> &UserProfile {
        &self.profile
    }

    /// Reset to original profile.
    pub fn reset(&mut self) {
        self.profile = self.original_profile.clone();
        self.has_changes = false;
        self.error_message = None;
        self.sync_inputs();
    }

    /// Render the rider type section.
    ///
    /// T124: Add rider type display to profile screen.
    fn render_rider_type_section(&self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.label(RichText::new("Rider Classification").size(18.0).strong());
            ui.add_space(8.0);

            if let Some(rider_type) = &self.rider_type {
                // Rider type display
                ui.horizontal(|ui| {
                    ui.label("Type:");
                    ui.label(
                        RichText::new(rider_type.name())
                            .strong()
                            .color(Color32::from_rgb(66, 133, 244)),
                    );
                });

                ui.add_space(4.0);

                // Description
                ui.label(RichText::new(rider_type.description()).weak().italics());

                ui.add_space(8.0);

                // Training focus recommendation
                ui.label("Suggested focus:");
                ui.label(
                    RichText::new(rider_type.training_focus())
                        .color(Color32::from_rgb(52, 168, 83)),
                );

                // Power profile if available
                if let Some(profile) = &self.power_profile {
                    ui.add_space(12.0);
                    ui.label(RichText::new("Power Profile").strong());
                    ui.add_space(4.0);

                    egui::Grid::new("power_profile_grid")
                        .num_columns(2)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("Neuromuscular (5s):");
                            self.render_profile_bar(ui, profile.neuromuscular);
                            ui.end_row();

                            ui.label("Anaerobic (1min):");
                            self.render_profile_bar(ui, profile.anaerobic);
                            ui.end_row();

                            ui.label("VO2max (5min):");
                            self.render_profile_bar(ui, profile.vo2max);
                            ui.end_row();

                            ui.label("Threshold (20min):");
                            self.render_profile_bar(ui, profile.threshold);
                            ui.end_row();
                        });
                }
            } else {
                ui.label(
                    RichText::new("Rider classification requires more ride data")
                        .weak()
                        .italics(),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Record rides with varied efforts to build your power profile")
                        .weak()
                        .small(),
                );
            }
        });
    }

    /// Render a power profile bar.
    fn render_profile_bar(&self, ui: &mut Ui, value: f32) {
        let width = 150.0;
        let height = 12.0;

        // Background
        let (rect, _response) =
            ui.allocate_exact_size(egui::Vec2::new(width, height), egui::Sense::hover());

        ui.painter().rect_filled(rect, 2.0, Color32::from_gray(60));

        // Fill based on value (0.0-1.5 typical range, 1.0 = average)
        let fill_width = (value.min(1.5) / 1.5 * width).max(0.0);
        let fill_color = if value > 1.1 {
            Color32::from_rgb(52, 168, 83) // Green for strength
        } else if value > 0.9 {
            Color32::from_rgb(66, 133, 244) // Blue for average
        } else {
            Color32::from_rgb(234, 67, 53) // Red for weakness
        };

        let fill_rect = egui::Rect::from_min_size(rect.min, egui::Vec2::new(fill_width, height));
        ui.painter().rect_filled(fill_rect, 2.0, fill_color);

        // Value label
        ui.label(RichText::new(format!("{:.2}", value)).small());
    }

    /// Render the HID device settings section.
    /// T092: Add HID device list and button mapping UI with learning mode.
    fn render_hid_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("USB Button Devices").size(18.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.show_hid { "Hide" } else { "Show" })
                        .clicked()
                    {
                        self.show_hid = !self.show_hid;
                    }
                });
            });

            ui.add_space(8.0);

            // Master HID toggle
            if ui
                .checkbox(
                    &mut self.hid_settings.enabled,
                    "Enable USB button device support",
                )
                .on_hover_text("Use USB HID devices like Stream Deck for button control")
                .changed()
            {
                self.has_changes = true;
            }

            if self.show_hid {
                ui.add_enabled_ui(self.hid_settings.enabled, |ui| {
                    ui.add_space(8.0);

                    // Device list
                    self.render_hid_device_list(ui);

                    ui.add_space(12.0);

                    // Button mappings for selected device
                    self.render_hid_button_mappings(ui);
                });
            }
        });
    }

    /// Render the list of detected HID devices.
    fn render_hid_device_list(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Detected Devices").strong());
        ui.add_space(4.0);

        if self.hid_settings.devices.is_empty() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("No USB button devices detected")
                        .weak()
                        .italics(),
                );
                if ui
                    .small_button("Scan")
                    .on_hover_text("Scan for connected USB devices")
                    .clicked()
                {
                    self.hid_settings.scan_requested = true;
                }
            });
        } else {
            for device in self.hid_settings.devices.clone() {
                ui.horizontal(|ui| {
                    // Device status indicator
                    let (status_color, status_text) = match &device.status {
                        HidDeviceStatus::Detected => (Color32::from_rgb(255, 193, 7), "Detected"),
                        HidDeviceStatus::Opening => (Color32::from_rgb(66, 133, 244), "Opening..."),
                        HidDeviceStatus::Open => (Color32::from_rgb(52, 168, 83), "Connected"),
                        HidDeviceStatus::Error(_) => (Color32::from_rgb(234, 67, 53), "Error"),
                        HidDeviceStatus::Disconnected => {
                            (Color32::from_rgb(158, 158, 158), "Disconnected")
                        }
                    };

                    ui.label(RichText::new("●").color(status_color));

                    // Device name and path
                    let is_selected = self.hid_settings.selected_device == Some(device.id);
                    let device_label = if device.is_known {
                        RichText::new(&device.name).strong()
                    } else {
                        RichText::new(&device.name)
                    };

                    if ui
                        .selectable_label(is_selected, device_label)
                        .on_hover_text(format!(
                            "{} ({})\nStatus: {}",
                            device.name,
                            device.display_path(),
                            status_text
                        ))
                        .clicked()
                    {
                        self.hid_settings.selected_device = Some(device.id);
                    }

                    // Button count if known
                    if let Some(count) = device.button_count {
                        ui.label(RichText::new(format!("{} buttons", count)).weak().small());
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Enable/disable toggle
                        let config = self.hid_settings.get_device_config(&device.id);
                        let mut enabled = config.map(|c| c.enabled).unwrap_or(true);
                        if ui
                            .checkbox(&mut enabled, "")
                            .on_hover_text("Enable this device")
                            .changed()
                        {
                            let device_clone = device.clone();
                            let cfg = self.hid_settings.get_or_create_device_config(&device_clone);
                            cfg.enabled = enabled;
                            self.has_changes = true;
                        }
                    });
                });
            }

            ui.add_space(4.0);
            if ui
                .small_button("Refresh")
                .on_hover_text("Refresh device list")
                .clicked()
            {
                self.hid_settings.scan_requested = true;
            }
        }
    }

    /// Render button mappings for the selected device.
    fn render_hid_button_mappings(&mut self, ui: &mut Ui) {
        let Some(selected_id) = self.hid_settings.selected_device else {
            ui.label(RichText::new("Select a device to configure button mappings").weak());
            return;
        };

        let device = self
            .hid_settings
            .devices
            .iter()
            .find(|d| d.id == selected_id)
            .cloned();

        let Some(device) = device else {
            return;
        };

        ui.label(
            RichText::new(format!("Button Mappings - {}", device.name))
                .strong()
                .size(14.0),
        );
        ui.add_space(4.0);

        // Learning mode indicator
        if self.hid_settings.learning_mode {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Press a button on the device...")
                        .color(Color32::from_rgb(66, 133, 244)),
                );
                if ui.small_button("Cancel").clicked() {
                    // Request to stop learning mode (will be handled by app.rs)
                    self.hid_settings.learning_mode_cancel_requested = true;
                    self.hid_settings.learning_mode = false;
                    self.hid_settings.learning_device_id = None;
                    self.hid_settings.learning_target = None;
                }
            });

            // Check if button was learned (set by app.rs polling ButtonInputHandler)
            if let Some(button_code) = self.hid_settings.learned_button_code.take() {
                self.hid_settings.learning_mode = false;
                self.hid_settings.learning_device_id = None;
                self.hid_settings.selecting_action_for = Some((selected_id, button_code));
            }

            ui.add_space(8.0);
        }

        // Action selection modal
        if let Some((_device_id, button_code)) = self.hid_settings.selecting_action_for {
            ui.group(|ui| {
                ui.label(
                    RichText::new(format!("Select action for Button #{}", button_code)).strong(),
                );
                ui.add_space(4.0);

                // Show action categories
                let actions = ButtonAction::all_actions();
                let mut selected_action = None;

                egui::Grid::new("action_selection_grid")
                    .num_columns(3)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        for (idx, action) in actions.iter().enumerate() {
                            if ui.button(action.display_name()).clicked() {
                                selected_action = Some(action.clone());
                            }
                            if (idx + 1) % 3 == 0 {
                                ui.end_row();
                            }
                        }
                    });

                ui.add_space(4.0);
                if ui.button("Cancel").clicked() {
                    self.hid_settings.selecting_action_for = None;
                }

                // Add mapping if action selected
                if let Some(action) = selected_action {
                    let device_clone = device.clone();
                    let config = self.hid_settings.get_or_create_device_config(&device_clone);
                    // Remove existing mapping for this button if any
                    config.mappings.retain(|m| m.button_code != button_code);
                    // Add new mapping
                    config.mappings.push(crate::hid::ButtonMappingConfig {
                        button_code,
                        action,
                        label: None,
                    });
                    self.hid_settings.selecting_action_for = None;
                    self.has_changes = true;
                }
            });

            ui.add_space(8.0);
        }

        // Current mappings table
        let config = self.hid_settings.get_device_config(&selected_id).cloned();
        let mappings = config.map(|c| c.mappings).unwrap_or_default();

        if mappings.is_empty() && !self.hid_settings.learning_mode {
            ui.label(
                RichText::new("No button mappings configured")
                    .weak()
                    .italics(),
            );
        } else {
            egui::Grid::new("button_mappings_grid")
                .num_columns(4)
                .striped(true)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Button").strong());
                    ui.label(RichText::new("Action").strong());
                    ui.label(RichText::new("Label").strong());
                    ui.label(""); // Actions column
                    ui.end_row();

                    let mut remove_button: Option<u8> = None;
                    for mapping in &mappings {
                        ui.label(format!("#{}", mapping.button_code));
                        ui.label(mapping.action.display_name());
                        ui.label(mapping.label.as_deref().unwrap_or("-"));

                        if ui
                            .small_button("✕")
                            .on_hover_text("Remove mapping")
                            .clicked()
                        {
                            remove_button = Some(mapping.button_code);
                        }
                        ui.end_row();
                    }

                    // Handle removal
                    if let Some(button_code) = remove_button {
                        let device_clone = device.clone();
                        let cfg = self.hid_settings.get_or_create_device_config(&device_clone);
                        cfg.mappings.retain(|m| m.button_code != button_code);
                        self.has_changes = true;
                    }
                });
        }

        ui.add_space(8.0);

        // Add mapping button
        if !self.hid_settings.learning_mode
            && self.hid_settings.selecting_action_for.is_none()
            && ui
                .button("+ Add Button Mapping")
                .on_hover_text("Press a button on the device to map it to an action")
                .clicked()
        {
            // Request to start learning mode (will be handled by app.rs)
            self.hid_settings.learning_mode = true;
            self.hid_settings.learning_device_id = Some(selected_id);
            self.hid_settings.learning_target = Some((selected_id, 0));
            self.hid_settings.learned_button_code = None;
            self.hid_settings.learning_mode_start_requested = Some(selected_id);
        }
    }

    /// Set HID configuration.
    /// T092: HID settings management.
    pub fn set_hid_config(&mut self, config: HidConfig) {
        self.hid_settings = HidSettings::from_config(&config);
    }

    /// Get current HID configuration.
    pub fn get_hid_config(&self) -> HidConfig {
        self.hid_settings.to_config()
    }

    /// Update detected HID devices.
    pub fn set_hid_devices(&mut self, devices: Vec<HidDevice>) {
        self.hid_settings.set_devices(devices);
    }

    /// Set learned button code from HID handler.
    pub fn set_learned_button(&mut self, button_code: u8) {
        if self.hid_settings.learning_mode {
            self.hid_settings.learned_button_code = Some(button_code);
        }
    }

    /// Render the mobile companion app settings section.
    /// T047: Add settings panel in desktop app for companion server configuration.
    fn render_companion_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("📱 Mobile Companion App").size(18.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.show_companion { "Hide" } else { "Show" })
                        .clicked()
                    {
                        self.show_companion = !self.show_companion;
                    }
                });
            });

            ui.add_space(8.0);

            // Master enable/disable toggle
            if ui
                .checkbox(
                    &mut self.companion_config.enabled,
                    "Enable companion server",
                )
                .on_hover_text("Allow mobile devices to connect and control workouts over LAN")
                .changed()
            {
                self.has_changes = true;
            }

            // T049: Server status indicator with connected client count
            if self.companion_server_running {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("● Running")
                            .color(Color32::from_rgb(50, 205, 50))
                            .small(),
                    );
                    // Show connected client count
                    let client_count = self.companion_clients.len();
                    if client_count > 0 {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!("📱 {} connected", client_count))
                                .color(Color32::from_rgb(52, 168, 83))
                                .small(),
                        );
                    }
                });
            }

            if self.show_companion {
                ui.add_enabled_ui(self.companion_config.enabled, |ui| {
                    ui.add_space(8.0);

                    // Server settings
                    ui.label(RichText::new("Server Settings").strong());
                    ui.add_space(4.0);

                    egui::Grid::new("companion_server_grid")
                        .num_columns(2)
                        .spacing([16.0, 8.0])
                        .show(ui, |ui| {
                            // Port setting
                            ui.label("Port:");
                            ui.horizontal(|ui| {
                                let port_response = ui.add(
                                    egui::TextEdit::singleline(&mut self.companion_port_input)
                                        .desired_width(80.0),
                                );
                                if port_response.changed() {
                                    self.has_changes = true;
                                    if let Ok(port) = self.companion_port_input.parse::<u16>() {
                                        if port >= 1024 {
                                            self.companion_config.port = port;
                                            self.error_message = None;
                                        } else {
                                            self.error_message =
                                                Some("Port must be 1024 or higher".to_string());
                                        }
                                    }
                                }
                                ui.label(
                                    RichText::new("(default: 9876)")
                                        .small()
                                        .color(Color32::GRAY),
                                );
                            });
                            ui.end_row();

                            // Max connections
                            ui.label("Max connections:");
                            let mut max_conn = self.companion_config.max_connections as i32;
                            if ui
                                .add(egui::Slider::new(&mut max_conn, 1..=10))
                                .on_hover_text("Maximum number of mobile devices that can connect")
                                .changed()
                            {
                                self.companion_config.max_connections = max_conn as u8;
                                self.has_changes = true;
                            }
                            ui.end_row();
                        });

                    ui.add_space(12.0);

                    // Authentication settings
                    ui.label(RichText::new("Authentication").strong());
                    ui.add_space(4.0);

                    // Require PIN toggle
                    if ui
                        .checkbox(
                            &mut self.companion_config.require_pin,
                            "Require PIN to connect",
                        )
                        .on_hover_text("Mobile devices must enter a PIN to access workout controls")
                        .changed()
                    {
                        self.has_changes = true;
                    }

                    // Display current PIN when server is running and PIN required
                    if self.companion_config.require_pin && self.companion_server_running {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label("Current PIN:");
                            if let Some(ref pin) = self.companion_current_pin {
                                ui.label(
                                    RichText::new(pin)
                                        .monospace()
                                        .size(20.0)
                                        .color(Color32::from_rgb(66, 133, 244)),
                                );
                            } else {
                                ui.label(RichText::new("------").monospace().color(Color32::GRAY));
                            }
                            // T048: Regenerate PIN button
                            if ui
                                .button("🔄 Regenerate PIN")
                                .on_hover_text("Generate a new random PIN")
                                .clicked()
                            {
                                self.regenerate_pin_requested = true;
                            }
                        });
                        ui.label(
                            RichText::new("Share this PIN with your mobile device to connect")
                                .small()
                                .color(Color32::GRAY),
                        );
                    }

                    // T048: QR Code and URL section (when server is running)
                    if self.companion_server_running {
                        ui.add_space(12.0);
                        ui.label(RichText::new("Quick Pairing").strong());
                        ui.add_space(4.0);

                        ui.horizontal(|ui| {
                            // QR Code display
                            if let Some(ref qr_data) = self.companion_qr_data {
                                // Render QR code using egui rectangles
                                let module_count = qr_data.len();
                                if module_count > 0 {
                                    let qr_size = 160.0; // Total QR code size in pixels
                                    let module_size = qr_size / module_count as f32;
                                    let quiet_zone = 2; // Quiet zone in modules

                                    // Reserve space for QR code with quiet zone
                                    let total_size =
                                        qr_size + (quiet_zone as f32 * module_size * 2.0);
                                    let (response, painter) = ui.allocate_painter(
                                        egui::vec2(total_size, total_size),
                                        egui::Sense::hover(),
                                    );

                                    let rect = response.rect;
                                    let offset = egui::vec2(
                                        quiet_zone as f32 * module_size,
                                        quiet_zone as f32 * module_size,
                                    );

                                    // Draw white background with quiet zone
                                    painter.rect_filled(rect, 4.0, Color32::WHITE);

                                    // Draw QR code modules
                                    for (y, row) in qr_data.iter().enumerate() {
                                        for (x, &is_dark) in row.iter().enumerate() {
                                            if is_dark {
                                                let module_rect = egui::Rect::from_min_size(
                                                    rect.min
                                                        + offset
                                                        + egui::vec2(
                                                            x as f32 * module_size,
                                                            y as f32 * module_size,
                                                        ),
                                                    egui::vec2(module_size, module_size),
                                                );
                                                painter.rect_filled(
                                                    module_rect,
                                                    0.0,
                                                    Color32::BLACK,
                                                );
                                            }
                                        }
                                    }
                                }
                            } else {
                                // Placeholder when QR not available
                                ui.group(|ui| {
                                    ui.set_min_size(egui::vec2(160.0, 160.0));
                                    ui.centered_and_justified(|ui| {
                                        ui.label(
                                            RichText::new("QR code loading...")
                                                .color(Color32::GRAY)
                                                .italics(),
                                        );
                                    });
                                });
                            }

                            ui.add_space(16.0);

                            // Connection info and buttons on the right side
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Scan QR code to connect")
                                        .color(Color32::GRAY)
                                        .small(),
                                );
                                ui.add_space(8.0);

                                // Connection URL display
                                if let Some(ref url) = self.companion_connection_url {
                                    ui.horizontal(|ui| {
                                        ui.label("URL:");
                                        ui.label(
                                            RichText::new(url)
                                                .monospace()
                                                .small()
                                                .color(Color32::from_rgb(100, 149, 237)),
                                        );
                                    });
                                }

                                ui.add_space(8.0);

                                // Copy URL button
                                if ui
                                    .button("📋 Copy URL")
                                    .on_hover_text("Copy connection URL to clipboard")
                                    .clicked()
                                {
                                    self.copy_url_requested = true;
                                }
                            });
                        });

                        // T049: Connected Devices section
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Connected Devices").strong());
                            ui.add_space(8.0);
                            let client_count = self.companion_clients.len();
                            let count_color = if client_count > 0 {
                                Color32::from_rgb(52, 168, 83) // Green
                            } else {
                                Color32::GRAY
                            };
                            ui.label(
                                RichText::new(format!("({})", client_count)).color(count_color),
                            );
                        });
                        ui.add_space(4.0);

                        if self.companion_clients.is_empty() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("📱").size(18.0).weak());
                                ui.add_space(4.0);
                                ui.label(RichText::new("No companion apps connected").weak());
                            });
                            ui.label(
                                RichText::new("Open the RustRide app on your phone to connect")
                                    .weak()
                                    .small(),
                            );
                        } else {
                            // Show each connected client with disconnect button
                            for client in &self.companion_clients {
                                let bg_color = if client.is_authenticated {
                                    Color32::from_rgba_unmultiplied(52, 168, 83, 30)
                                } else {
                                    Color32::from_rgba_unmultiplied(251, 188, 4, 30)
                                };

                                egui::Frame::new()
                                    .fill(bg_color)
                                    .inner_margin(12.0)
                                    .corner_radius(8.0)
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width() - 16.0);

                                        ui.horizontal(|ui| {
                                            // Icon
                                            ui.label(RichText::new("📱").size(24.0));
                                            ui.add_space(8.0);

                                            ui.vertical(|ui| {
                                                // IP Address with auth status
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(&client.remote_addr).strong(),
                                                    );
                                                    if client.is_authenticated {
                                                        ui.label(
                                                            RichText::new(" ✓ Authenticated")
                                                                .color(Color32::from_rgb(
                                                                    52, 168, 83,
                                                                ))
                                                                .small(),
                                                        );
                                                    } else {
                                                        ui.label(
                                                            RichText::new(" ○ Pending auth")
                                                                .color(Color32::from_rgb(
                                                                    251, 188, 4,
                                                                ))
                                                                .small(),
                                                        );
                                                    }
                                                });

                                                // Connection details
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "Connected: {}",
                                                            client.connected_at
                                                        ))
                                                        .weak()
                                                        .small(),
                                                    );
                                                    if client.subscribed_to_metrics {
                                                        ui.add_space(8.0);
                                                        ui.label(
                                                            RichText::new("📊 Streaming metrics")
                                                                .color(Color32::from_rgb(
                                                                    66, 133, 244,
                                                                ))
                                                                .small(),
                                                        );
                                                    }
                                                });
                                            });

                                            // Disconnect button on the right
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if ui
                                                        .button(
                                                            RichText::new("Disconnect").color(
                                                                Color32::from_rgb(234, 67, 53),
                                                            ),
                                                        )
                                                        .on_hover_text("Disconnect this device")
                                                        .clicked()
                                                    {
                                                        self.disconnect_companion_session_id =
                                                            Some(client.session_id);
                                                    }
                                                },
                                            );
                                        });
                                    });

                                ui.add_space(8.0);
                            }
                        }
                    }

                    ui.add_space(12.0);

                    // Session settings
                    ui.label(RichText::new("Session").strong());
                    ui.add_space(4.0);

                    egui::Grid::new("companion_session_grid")
                        .num_columns(2)
                        .spacing([16.0, 8.0])
                        .show(ui, |ui| {
                            // Session timeout
                            ui.label("Session timeout:");
                            let timeout_options = [
                                (0, "No timeout"),
                                (1800, "30 minutes"),
                                (3600, "1 hour"),
                                (7200, "2 hours"),
                            ];
                            let current_timeout = self.companion_config.session_timeout_secs;
                            let current_label = timeout_options
                                .iter()
                                .find(|(v, _)| *v == current_timeout)
                                .map(|(_, l)| *l)
                                .unwrap_or("Custom");

                            egui::ComboBox::from_id_salt("companion_timeout")
                                .selected_text(current_label)
                                .show_ui(ui, |ui| {
                                    for (value, label) in timeout_options {
                                        if ui
                                            .selectable_label(current_timeout == value, label)
                                            .clicked()
                                        {
                                            self.companion_config.session_timeout_secs = value;
                                            self.has_changes = true;
                                        }
                                    }
                                });
                            ui.end_row();
                        });

                    ui.add_space(12.0);

                    // Info box
                    ui.group(|ui| {
                        ui.set_min_width(ui.available_width() - 16.0);
                        ui.label(
                            RichText::new("ℹ️ How to Connect")
                                .strong()
                                .color(Color32::from_rgb(66, 133, 244)),
                        );
                        ui.add_space(4.0);
                        ui.label("1. Enable the companion server above");
                        ui.label("2. Open the RustRide companion app on your mobile device");
                        ui.label("3. Ensure both devices are on the same WiFi network");
                        ui.label(
                            "4. The app will auto-discover this computer, or scan the QR code",
                        );
                        if self.companion_config.require_pin {
                            ui.label("5. Enter the PIN shown above when prompted");
                        }
                    });
                });
            }
        });
    }

    /// Render the accessibility settings section.
    /// T047, T060, T065, T113, T131: Comprehensive accessibility settings UI.
    fn render_accessibility_section(&mut self, ui: &mut Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width() - 16.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Accessibility").size(18.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.show_accessibility {
                            "Hide"
                        } else {
                            "Show"
                        })
                        .clicked()
                    {
                        self.show_accessibility = !self.show_accessibility;
                    }
                });
            });

            ui.add_space(8.0);

            if self.show_accessibility {
                // T065: Theme preference
                ui.label(RichText::new("Theme").strong());
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            self.theme_preference == ThemePreference::FollowSystem,
                            "Follow System",
                        )
                        .on_hover_text("Automatically match your system's light/dark mode")
                        .clicked()
                    {
                        self.theme_preference = ThemePreference::FollowSystem;
                        self.has_changes = true;
                    }
                    if ui
                        .selectable_label(self.theme_preference == ThemePreference::Light, "Light")
                        .clicked()
                    {
                        self.theme_preference = ThemePreference::Light;
                        self.has_changes = true;
                    }
                    if ui
                        .selectable_label(self.theme_preference == ThemePreference::Dark, "Dark")
                        .clicked()
                    {
                        self.theme_preference = ThemePreference::Dark;
                        self.has_changes = true;
                    }
                });

                ui.add_space(12.0);

                // T047: Colorblind mode
                ui.label(RichText::new("Color Vision").strong());
                ui.horizontal(|ui| {
                    let modes = [
                        ("Normal", "normal"),
                        ("Protanopia", "protanopia"),
                        ("Deuteranopia", "deuteranopia"),
                        ("Tritanopia", "tritanopia"),
                    ];
                    for (label, mode) in modes {
                        if ui
                            .selectable_label(self.accessibility_settings.color_mode == mode, label)
                            .clicked()
                        {
                            self.accessibility_settings.color_mode = mode.to_string();
                            self.has_changes = true;
                        }
                    }
                });

                ui.add_space(8.0);

                // T047: High contrast mode
                if ui
                    .checkbox(
                        &mut self.accessibility_settings.high_contrast,
                        "High Contrast Mode",
                    )
                    .on_hover_text("WCAG AAA compliant 7:1 contrast ratio")
                    .changed()
                {
                    self.has_changes = true;
                }

                // Reduce motion
                if ui
                    .checkbox(
                        &mut self.accessibility_settings.reduce_motion,
                        "Reduce Motion",
                    )
                    .on_hover_text("Minimize animations for motion sensitivity")
                    .changed()
                {
                    self.has_changes = true;
                }

                ui.add_space(12.0);

                // T113: Language selection
                ui.label(RichText::new("Language").strong());
                let languages = [
                    ("English", "en-US"),
                    ("Español", "es"),
                    ("Français", "fr"),
                    ("Deutsch", "de"),
                    ("Italiano", "it"),
                ];
                ui.horizontal(|ui| {
                    for (label, code) in languages {
                        if ui
                            .selectable_label(self.locale_settings.language == code, label)
                            .clicked()
                        {
                            self.locale_settings.language = code.to_string();
                            self.has_changes = true;
                        }
                    }
                });

                ui.add_space(12.0);

                // T131: Voice control settings
                ui.label(RichText::new("Voice Control").strong());
                if ui
                    .checkbox(
                        &mut self.accessibility_settings.voice_control_enabled,
                        "Enable Voice Control",
                    )
                    .on_hover_text(
                        "Control the app with voice commands (start, pause, resume, end, skip)",
                    )
                    .changed()
                {
                    self.has_changes = true;
                }

                // Screen reader support
                if ui
                    .checkbox(
                        &mut self.accessibility_settings.screen_reader_enabled,
                        "Screen Reader Optimizations",
                    )
                    .on_hover_text("Optimize for NVDA, VoiceOver, and Orca screen readers")
                    .changed()
                {
                    self.has_changes = true;
                }

                ui.add_space(12.0);

                // T092: TV Mode settings
                ui.separator();
                ui.add_space(8.0);
                ui.label(RichText::new("TV Mode").strong());
                ui.label(
                    RichText::new("Optimized for large displays (65\"+) at 3+ meter distance")
                        .color(Color32::GRAY)
                        .small(),
                );

                if ui
                    .checkbox(&mut self.tv_mode_enabled, "Enable TV Mode")
                    .on_hover_text("Enlarge fonts and simplify layout for viewing from a distance")
                    .changed()
                {
                    self.has_changes = true;
                }

                if self.tv_mode_enabled {
                    ui.horizontal(|ui| {
                        ui.label("Font Scale:");
                        if ui
                            .add(
                                egui::Slider::new(&mut self.tv_mode_font_scale, 1.5..=3.0)
                                    .text("x")
                                    .step_by(0.1),
                            )
                            .changed()
                        {
                            self.has_changes = true;
                        }
                    });
                }

                ui.add_space(12.0);

                // T060: Restart onboarding
                ui.separator();
                ui.add_space(8.0);
                ui.label(RichText::new("Onboarding").strong());
                if ui
                    .button("Restart Onboarding Tutorial")
                    .on_hover_text("Start the onboarding wizard again to re-configure your setup")
                    .clicked()
                {
                    self.restart_onboarding_requested = true;
                    self.has_changes = true;
                }

                if self.restart_onboarding_requested {
                    ui.label(
                        RichText::new("Onboarding will restart when you save settings")
                            .color(Color32::from_rgb(251, 188, 4))
                            .small(),
                    );
                }
            }
        });
    }

    /// Set accessibility configuration.
    pub fn set_accessibility_config(&mut self, config: AccessibilitySettings) {
        self.accessibility_settings = config;
    }

    /// Get current accessibility configuration.
    pub fn get_accessibility_config(&self) -> &AccessibilitySettings {
        &self.accessibility_settings
    }

    /// Set locale configuration.
    pub fn set_locale_config(&mut self, config: LocaleSettings) {
        self.locale_settings = config;
    }

    /// Get current locale configuration.
    pub fn get_locale_config(&self) -> &LocaleSettings {
        &self.locale_settings
    }

    /// Check if onboarding restart was requested.
    pub fn should_restart_onboarding(&self) -> bool {
        self.restart_onboarding_requested
    }

    /// Clear the restart onboarding flag.
    pub fn clear_restart_onboarding(&mut self) {
        self.restart_onboarding_requested = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_action_navigate_to_strava_settings() {
        let action = SettingsAction::NavigateToStravaSettings;
        assert_eq!(action, SettingsAction::NavigateToStravaSettings);
    }

    #[test]
    fn test_settings_action_navigate_to_trainingpeaks_settings() {
        let action = SettingsAction::NavigateToTrainingPeaksSettings;
        assert_eq!(action, SettingsAction::NavigateToTrainingPeaksSettings);
    }

    #[test]
    fn test_settings_action_navigate_to_garmin_settings() {
        let action = SettingsAction::NavigateToGarminSettings;
        assert_eq!(action, SettingsAction::NavigateToGarminSettings);
    }

    #[test]
    fn test_settings_action_navigation_not_equal() {
        assert_ne!(
            SettingsAction::NavigateToStravaSettings,
            SettingsAction::NavigateToTrainingPeaksSettings
        );
        assert_ne!(
            SettingsAction::NavigateToStravaSettings,
            SettingsAction::NavigateToGarminSettings
        );
        assert_ne!(
            SettingsAction::NavigateToGarminSettings,
            SettingsAction::NavigateToTrainingPeaksSettings
        );
        assert_ne!(
            SettingsAction::NavigateToStravaSettings,
            SettingsAction::None
        );
        assert_ne!(
            SettingsAction::NavigateToTrainingPeaksSettings,
            SettingsAction::None
        );
        assert_ne!(
            SettingsAction::NavigateToGarminSettings,
            SettingsAction::None
        );
    }

    #[test]
    fn test_settings_screen_pending_navigation_initial() {
        let profile = UserProfile::default();
        let screen = SettingsScreen::new(profile);
        assert!(screen.pending_navigation.is_none());
    }

    #[test]
    fn test_platform_states_includes_trainingpeaks() {
        let profile = UserProfile::default();
        let screen = SettingsScreen::new(profile);

        let has_trainingpeaks = screen
            .platform_states
            .iter()
            .any(|(p, _)| *p == SyncPlatform::TrainingPeaks);

        assert!(
            has_trainingpeaks,
            "TrainingPeaks should be in platform_states"
        );
    }

    #[test]
    fn test_platform_states_includes_garmin_connect() {
        let profile = UserProfile::default();
        let screen = SettingsScreen::new(profile);

        let has_garmin = screen
            .platform_states
            .iter()
            .any(|(p, _)| *p == SyncPlatform::GarminConnect);

        assert!(has_garmin, "GarminConnect should be in platform_states");
    }

    #[test]
    fn test_garmin_connect_has_settings_screen() {
        // Verify GarminConnect is matched as having a dedicated settings screen
        let platform = SyncPlatform::GarminConnect;
        let has_settings_screen = matches!(
            platform,
            SyncPlatform::Strava | SyncPlatform::GarminConnect | SyncPlatform::TrainingPeaks
        );
        assert!(
            has_settings_screen,
            "GarminConnect should have a dedicated settings screen"
        );
    }

    #[test]
    fn test_set_platform_connected_trainingpeaks() {
        let profile = UserProfile::default();
        let mut screen = SettingsScreen::new(profile);

        // Initially not connected
        let initial_connected = screen
            .platform_states
            .iter()
            .find(|(p, _)| *p == SyncPlatform::TrainingPeaks)
            .map(|(_, c)| *c)
            .unwrap_or(false);
        assert!(!initial_connected);

        // Set connected
        screen.set_platform_connected(SyncPlatform::TrainingPeaks, true);

        let connected = screen
            .platform_states
            .iter()
            .find(|(p, _)| *p == SyncPlatform::TrainingPeaks)
            .map(|(_, c)| *c)
            .unwrap_or(false);
        assert!(connected);
    }

    #[test]
    fn test_get_connected_platforms() {
        let profile = UserProfile::default();
        let mut screen = SettingsScreen::new(profile);

        // Initially no platforms connected
        assert!(screen.get_connected_platforms().is_empty());

        // Connect TrainingPeaks
        screen.set_platform_connected(SyncPlatform::TrainingPeaks, true);
        let connected = screen.get_connected_platforms();
        assert!(connected.contains(&SyncPlatform::TrainingPeaks));

        // Connect Strava too
        screen.set_platform_connected(SyncPlatform::Strava, true);
        let connected = screen.get_connected_platforms();
        assert!(connected.contains(&SyncPlatform::Strava));
        assert!(connected.contains(&SyncPlatform::TrainingPeaks));
    }
}
