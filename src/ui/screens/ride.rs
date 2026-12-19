//! Ride screen implementation.
//!
//! T048: Implement ride screen layout with metric panels
//! T051: Implement "End Ride" button
//! T053: Implement keyboard shortcut: Space for pause
//! T066: Theme changes do not disrupt active ride display (egui redraws safely)
//! T076: Extend ride screen with workout progress bar
//! T077: Display current interval, target power, time remaining
//! T078: Implement pause/resume/skip interval buttons
//! T079: Implement keyboard shortcuts: +/- for power adjustment
//! T105: Integrate 3D view into ride screen
//! T107: Wire power data to World3D::update()
//! T110: Implement full-screen mode toggle
//! T111: Implement configurable metric panel layout

use std::collections::HashMap;
use std::time::Instant;

use egui::{Align, Color32, Layout, RichText, Ui, Vec2};
use uuid::Uuid;

use crate::integrations::mqtt::fan::FanState;
use crate::integrations::mqtt::ConnectionState as MqttConnectionState;
use crate::integrations::weather::{WeatherData, WeatherUnits};
use crate::metrics::analytics::sweet_spot::SweetSpotRecommender;
use crate::metrics::calculator::AggregatedMetrics;
use crate::recording::types::RecordingStatus;
use crate::sensors::quality::QualityStats;
use crate::sensors::smo2::SmO2Reading;
use crate::sensors::{CyclingDynamicsData, DynamicsAverages};
use crate::storage::config::{DashboardLayout, MetricType};
use crate::ui::theme::zone_colors;
use crate::ui::widgets::{
    BalanceBar, HudConnectionState, InlineHudSensorStatus, MetricDisplay, MetricSize, SmO2Display,
    SmO2Placeholder, SmO2WidgetSize, WeatherPlaceholder, WeatherWidget, WeatherWidgetSize,
};
use crate::video::{VideoFrame, VideoTextureManager};
use crate::workouts::types::{SegmentProgress, SegmentType, Workout, WorkoutStatus};

use super::Screen;

/// Ride mode (free ride or structured workout).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RideMode {
    #[default]
    FreeRide,
    Workout,
    World3D,
}

/// Ride view mode (what content to display on the ride screen).
///
/// T091: These views can be switched via HID button actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RideView {
    /// Show primary metrics display (power, HR, cadence, etc.)
    #[default]
    Metrics,
    /// Show map/route view (for World3D or imported routes)
    Map,
    /// Show workout progress and interval details
    Workout,
}

/// Ride screen state.
pub struct RideScreen {
    /// Current ride mode
    pub mode: RideMode,
    /// Current view mode (T091: switchable via HID buttons)
    pub current_view: RideView,
    /// Recording status
    pub recording_status: RecordingStatus,
    /// Is ride paused
    pub is_paused: bool,
    /// Current metrics
    pub metrics: AggregatedMetrics,
    /// Elapsed time in seconds
    pub elapsed_seconds: u32,
    /// Show end ride confirmation
    pub show_end_dialog: bool,
    /// Loaded workout (if in workout mode)
    pub workout: Option<Workout>,
    /// Current workout status
    pub workout_status: WorkoutStatus,
    /// Current segment progress
    pub segment_progress: Option<SegmentProgress>,
    /// Target power (from workout engine)
    pub target_power: Option<u16>,
    /// Power offset adjustment
    pub power_offset: i16,
    /// Current segment type
    pub current_segment_type: Option<SegmentType>,
    /// Current segment text event
    pub text_event: Option<String>,
    /// Full-screen mode (hides top bar and shows only essential metrics)
    pub full_screen_mode: bool,
    /// Dashboard layout configuration
    pub dashboard_layout: DashboardLayout,
    /// 3D world mode enabled
    pub world_3d_enabled: bool,
    /// Last frame time for delta calculation
    pub last_frame_time: Option<Instant>,
    /// Athlete's FTP for Sweet Spot calculation
    pub ftp: u16,
    /// T043: Current route gradient (for incline controller)
    pub current_gradient: f32,
    /// T052: Current cycling dynamics data
    pub dynamics_data: Option<CyclingDynamicsData>,
    /// T052: Session dynamics averages
    pub dynamics_averages: DynamicsAverages,
    /// T052: Whether to show dynamics panel
    pub show_dynamics_panel: bool,
    /// T099: Current weather data (if available)
    pub weather_data: Option<WeatherData>,
    /// T099: Weather display units
    pub weather_units: WeatherUnits,
    /// T099: Whether weather is enabled
    pub weather_enabled: bool,
    /// T117: Current SmO2 reading (if sensor connected)
    pub smo2_reading: Option<SmO2Reading>,
    /// T117: SmO2 reading history for trend display
    pub smo2_history: Vec<SmO2Reading>,
    /// T117: Whether SmO2 display is enabled
    pub smo2_enabled: bool,
    /// T125: Whether video panel is enabled
    pub video_enabled: bool,
    /// T125: Whether video panel is visible (togglable during ride)
    pub video_panel_visible: bool,
    /// T125: Current video frame for display
    pub video_frame: Option<VideoFrame>,
    /// T125: Video texture manager for egui rendering
    pub video_texture_manager: VideoTextureManager,
    /// T125: Current video playback speed
    pub video_playback_speed: f32,
    /// T125: Whether video is paused
    pub video_paused: bool,
    /// T009-3.5: Connection quality state for HUD display
    pub connection_quality_state: HudConnectionState,
    /// MQTT connection state for fan control status display
    pub mqtt_connection_state: Option<MqttConnectionState>,
    /// Whether MQTT is enabled in settings
    pub mqtt_enabled: bool,
    /// Fan control panel expanded/collapsed state (T012/6.1)
    pub fan_control_panel_expanded: bool,
    /// Current fan states from the fan controller (T012/6.1)
    pub fan_states: HashMap<Uuid, FanState>,
    /// Manual speed override value for slider (T012/6.1)
    pub manual_speed_value: u8,
    /// Currently selected fan profile ID for manual control (T012/6.1)
    pub selected_fan_id: Option<Uuid>,
    /// Pending fan control action to be processed by the app (T012/6.2)
    pending_fan_action: Option<FanControlAction>,
}

impl Default for RideScreen {
    fn default() -> Self {
        Self {
            mode: RideMode::FreeRide,
            current_view: RideView::Metrics,
            recording_status: RecordingStatus::Idle,
            is_paused: false,
            metrics: AggregatedMetrics::default(),
            elapsed_seconds: 0,
            show_end_dialog: false,
            workout: None,
            workout_status: WorkoutStatus::NotStarted,
            segment_progress: None,
            target_power: None,
            power_offset: 0,
            current_segment_type: None,
            text_event: None,
            full_screen_mode: false,
            dashboard_layout: DashboardLayout::default(),
            world_3d_enabled: false,
            last_frame_time: None,
            ftp: 200, // Default FTP
            current_gradient: 0.0,
            dynamics_data: None,
            dynamics_averages: DynamicsAverages::default(),
            show_dynamics_panel: true,
            weather_data: None,
            weather_units: WeatherUnits::Metric,
            weather_enabled: false,
            smo2_reading: None,
            smo2_history: Vec::new(),
            smo2_enabled: false,
            video_enabled: false,
            video_panel_visible: true,
            video_frame: None,
            video_texture_manager: VideoTextureManager::new(),
            video_playback_speed: 1.0,
            video_paused: false,
            connection_quality_state: HudConnectionState::default(),
            mqtt_connection_state: None,
            mqtt_enabled: false,
            fan_control_panel_expanded: false,
            fan_states: HashMap::new(),
            manual_speed_value: 50,
            selected_fan_id: None,
            pending_fan_action: None,
        }
    }
}

impl RideScreen {
    /// T117: Update current SmO2 reading.
    pub fn update_smo2(&mut self, reading: Option<SmO2Reading>) {
        if let Some(ref r) = reading {
            // Add to history, keeping last 60 readings (~1 minute at 1Hz)
            self.smo2_history.push(r.clone());
            if self.smo2_history.len() > 60 {
                self.smo2_history.remove(0);
            }
        }
        self.smo2_reading = reading;
    }

    /// T117: Enable or disable SmO2 display.
    pub fn set_smo2_enabled(&mut self, enabled: bool) {
        self.smo2_enabled = enabled;
    }

    /// T117: Clear SmO2 history.
    pub fn clear_smo2_history(&mut self) {
        self.smo2_history.clear();
    }

    /// T099: Update current weather data.
    pub fn update_weather(&mut self, data: Option<WeatherData>) {
        self.weather_data = data;
    }

    /// T099: Set weather display units.
    pub fn set_weather_units(&mut self, units: WeatherUnits) {
        self.weather_units = units;
    }

    /// T099: Enable or disable weather display.
    pub fn set_weather_enabled(&mut self, enabled: bool) {
        self.weather_enabled = enabled;
    }

    /// T125: Update current video frame.
    pub fn update_video_frame(&mut self, frame: Option<VideoFrame>) {
        self.video_frame = frame;
    }

    /// T125: Set video enabled state.
    pub fn set_video_enabled(&mut self, enabled: bool) {
        self.video_enabled = enabled;
        if !enabled {
            self.video_frame = None;
            self.video_texture_manager.clear();
        }
    }

    /// T125: Toggle video panel visibility.
    pub fn toggle_video_panel(&mut self) {
        self.video_panel_visible = !self.video_panel_visible;
    }

    /// T125: Update video playback speed.
    pub fn set_video_playback_speed(&mut self, speed: f32) {
        self.video_playback_speed = speed;
    }

    /// T125: Set video paused state.
    pub fn set_video_paused(&mut self, paused: bool) {
        self.video_paused = paused;
    }

    /// T009-3.5: Update sensor connection quality for HUD display.
    ///
    /// This should be called periodically with the latest quality stats
    /// from all connected sensors.
    pub fn update_connection_quality(&mut self, stats: Vec<QualityStats>) {
        self.connection_quality_state = HudConnectionState::from_stats(stats);
    }

    /// T009-3.5: Check if any sensor has poor connection quality.
    pub fn has_poor_connection_quality(&self) -> bool {
        self.connection_quality_state.has_poor_quality
    }

    /// T009-3.5: Check if any sensor has degraded connection quality (fair or poor).
    pub fn has_degraded_connection_quality(&self) -> bool {
        self.connection_quality_state.has_degraded_quality
    }

    /// T009-3.5: Get the number of connected sensors.
    pub fn connected_sensor_count(&self) -> usize {
        self.connection_quality_state.connected_count
    }

    /// Update MQTT connection state for status display.
    ///
    /// This should be called periodically with the latest connection state
    /// from the MQTT client to show fan control status in the ride screen.
    pub fn update_mqtt_state(&mut self, state: MqttConnectionState, enabled: bool) {
        self.mqtt_connection_state = Some(state);
        self.mqtt_enabled = enabled;
    }

    /// Set whether MQTT is enabled.
    pub fn set_mqtt_enabled(&mut self, enabled: bool) {
        self.mqtt_enabled = enabled;
    }

    /// Check if MQTT is connected.
    pub fn is_mqtt_connected(&self) -> bool {
        matches!(
            self.mqtt_connection_state,
            Some(MqttConnectionState::Connected)
        )
    }

    /// Check if MQTT is reconnecting.
    pub fn is_mqtt_reconnecting(&self) -> bool {
        matches!(
            self.mqtt_connection_state,
            Some(MqttConnectionState::Reconnecting { .. })
        )
    }

    /// Get the MQTT status text for display.
    pub fn mqtt_status_text(&self) -> &str {
        match &self.mqtt_connection_state {
            Some(MqttConnectionState::Connected) => "Fan Connected",
            Some(MqttConnectionState::Connecting) => "Connecting...",
            Some(MqttConnectionState::Reconnecting { attempt }) => {
                // Return static string, attempt can be shown separately
                let _ = attempt; // Acknowledge we're ignoring attempt for now
                "Reconnecting..."
            }
            Some(MqttConnectionState::ConnectionLost) => "Connection Lost",
            Some(MqttConnectionState::Disconnected) | None => "Fan Disconnected",
        }
    }

    /// Get the MQTT status color for display.
    pub fn mqtt_status_color(&self) -> Color32 {
        match &self.mqtt_connection_state {
            Some(MqttConnectionState::Connected) => Color32::from_rgb(52, 168, 83), // Green
            Some(MqttConnectionState::Connecting) => Color32::from_rgb(66, 133, 244), // Blue
            Some(MqttConnectionState::Reconnecting { .. }) => Color32::from_rgb(251, 188, 4), // Yellow
            Some(MqttConnectionState::ConnectionLost) => Color32::from_rgb(234, 67, 53),      // Red
            Some(MqttConnectionState::Disconnected) | None => Color32::GRAY,
        }
    }

    /// Get the MQTT status icon for display.
    pub fn mqtt_status_icon(&self) -> &str {
        match &self.mqtt_connection_state {
            Some(MqttConnectionState::Connected) => "🌀", // Fan/wind icon
            Some(MqttConnectionState::Connecting) => "⏳",
            Some(MqttConnectionState::Reconnecting { .. }) => "🔄",
            Some(MqttConnectionState::ConnectionLost) => "⚠",
            Some(MqttConnectionState::Disconnected) | None => "○",
        }
    }

    /// T012/6.1: Update fan states from the fan controller.
    ///
    /// This should be called periodically with the latest fan states
    /// so the ride screen can display current fan speed and status.
    pub fn update_fan_states(&mut self, states: HashMap<Uuid, FanState>) {
        // Select the first fan if none is selected and we have states
        if self.selected_fan_id.is_none() && !states.is_empty() {
            self.selected_fan_id = states.keys().next().copied();
        }

        // Update manual speed value to match current speed if in auto mode
        if let Some(id) = self.selected_fan_id {
            if let Some(state) = states.get(&id) {
                if state.auto_mode {
                    self.manual_speed_value = state.current_speed;
                }
            }
        }

        self.fan_states = states;
    }

    /// T012/6.1: Toggle the fan control panel visibility.
    pub fn toggle_fan_control_panel(&mut self) {
        self.fan_control_panel_expanded = !self.fan_control_panel_expanded;
    }

    /// T012/6.1: Set the fan control panel visibility.
    pub fn set_fan_control_panel_expanded(&mut self, expanded: bool) {
        self.fan_control_panel_expanded = expanded;
    }

    /// T012/6.1: Get the currently selected fan state.
    pub fn get_selected_fan_state(&self) -> Option<&FanState> {
        self.selected_fan_id
            .as_ref()
            .and_then(|id| self.fan_states.get(id))
    }

    /// T012/6.1: Get the current fan speed for display.
    pub fn get_current_fan_speed(&self) -> u8 {
        self.get_selected_fan_state()
            .map(|s| s.current_speed)
            .unwrap_or(0)
    }

    /// T012/6.1: Check if fan is in auto mode.
    pub fn is_fan_auto_mode(&self) -> bool {
        self.get_selected_fan_state()
            .map(|s| s.auto_mode)
            .unwrap_or(true)
    }

    /// T012/6.1: Check if fan is currently on.
    pub fn is_fan_on(&self) -> bool {
        self.get_selected_fan_state()
            .map(|s| s.is_on)
            .unwrap_or(false)
    }

    /// T012/6.1: Select a fan profile for manual control.
    pub fn select_fan(&mut self, id: Uuid) {
        if self.fan_states.contains_key(&id) {
            self.selected_fan_id = Some(id);
            // Update manual speed value to match selected fan
            if let Some(state) = self.fan_states.get(&id) {
                self.manual_speed_value = state.current_speed;
            }
        }
    }

    /// T012/6.1: Set the manual speed value from slider.
    ///
    /// This only updates the local value; the actual speed change
    /// is triggered by the app when it processes the change.
    pub fn set_manual_speed_value(&mut self, speed: u8) {
        self.manual_speed_value = speed.min(100);
    }

    /// T012/6.2: Take the pending fan control action if any.
    ///
    /// Returns and clears the pending action. The app should call this
    /// each frame to check for and process user interactions with the
    /// fan control panel.
    pub fn take_pending_fan_action(&mut self) -> Option<FanControlAction> {
        self.pending_fan_action.take()
    }
}

impl RideScreen {
    /// Create a new ride screen.
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a free ride.
    pub fn start_free_ride(&mut self) {
        self.mode = RideMode::FreeRide;
        self.recording_status = RecordingStatus::Recording;
        self.is_paused = false;
        self.elapsed_seconds = 0;
        self.metrics = AggregatedMetrics::default();
        self.workout = None;
        self.workout_status = WorkoutStatus::NotStarted;
        self.segment_progress = None;
        self.target_power = None;
        self.power_offset = 0;
    }

    /// Start a workout ride.
    pub fn start_workout(&mut self, workout: Workout) {
        self.mode = RideMode::Workout;
        self.recording_status = RecordingStatus::Recording;
        self.is_paused = false;
        self.elapsed_seconds = 0;
        self.metrics = AggregatedMetrics::default();
        self.workout = Some(workout);
        self.workout_status = WorkoutStatus::InProgress;
        self.power_offset = 0;
    }

    /// Start a 3D world ride.
    pub fn start_world_ride(&mut self) {
        self.mode = RideMode::World3D;
        self.recording_status = RecordingStatus::Recording;
        self.is_paused = false;
        self.elapsed_seconds = 0;
        self.metrics = AggregatedMetrics::default();
        self.workout = None;
        self.workout_status = WorkoutStatus::NotStarted;
        self.power_offset = 0;
        self.world_3d_enabled = true;
        self.last_frame_time = Some(Instant::now());
    }

    /// Get the delta time since the last frame for 3D updates.
    pub fn get_delta_time(&mut self) -> f32 {
        let now = Instant::now();
        let delta = self
            .last_frame_time
            .map(|t| now.duration_since(t).as_secs_f32())
            .unwrap_or(0.0);
        self.last_frame_time = Some(now);
        delta.min(0.1) // Cap at 100ms to avoid large jumps
    }

    /// Update workout progress from engine.
    pub fn update_workout_progress(
        &mut self,
        progress: Option<SegmentProgress>,
        target_power: Option<u16>,
        segment_type: Option<SegmentType>,
        text_event: Option<String>,
        status: WorkoutStatus,
    ) {
        self.segment_progress = progress;
        self.target_power = target_power;
        self.current_segment_type = segment_type;
        self.text_event = text_event;
        self.workout_status = status;
    }

    /// Render the ride screen.
    pub fn show(&mut self, ui: &mut Ui) -> Option<Screen> {
        let mut next_screen = None;

        // Handle keyboard shortcuts
        if ui.input(|i| i.key_pressed(egui::Key::Space)) {
            self.is_paused = !self.is_paused;
        }

        // Full-screen toggle (F key or Escape to exit)
        if ui.input(|i| i.key_pressed(egui::Key::F)) {
            self.full_screen_mode = !self.full_screen_mode;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.full_screen_mode {
            self.full_screen_mode = false;
        }

        // Power offset shortcuts (+/-)
        if self.mode == RideMode::Workout {
            if ui.input(|i| i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals)) {
                self.power_offset += 5;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Minus)) {
                self.power_offset -= 5;
            }
        }

        // T012/6.1: Fan control panel toggle shortcut (G key)
        if ui.input(|i| i.key_pressed(egui::Key::G)) {
            self.toggle_fan_control_panel();
        }

        if self.full_screen_mode {
            // Full-screen mode: show only essential metrics in large format
            self.render_full_screen_mode(ui);
        } else {
            // Normal mode: show all UI elements
            ui.vertical(|ui| {
                // Top bar with ride controls
                self.render_top_bar(ui);

                ui.add_space(8.0);

                // Workout progress bar (if in workout mode)
                if self.mode == RideMode::Workout {
                    self.render_workout_progress(ui);
                    ui.add_space(8.0);
                }

                // Main metrics area
                self.render_main_metrics(ui);

                ui.add_space(16.0);

                // Workout controls (if in workout mode)
                if self.mode == RideMode::Workout {
                    self.render_workout_controls(ui);
                    ui.add_space(8.0);
                }

                // Secondary metrics
                self.render_secondary_metrics(ui);

                // Cycling dynamics panel (T052)
                if self.show_dynamics_panel {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - 220.0) / 2.0);
                        self.render_dynamics_panel(ui);
                    });
                }

                // T117: SmO2 display panel
                if self.smo2_enabled {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - 140.0) / 2.0);
                        if let Some(ref reading) = self.smo2_reading {
                            SmO2Display::new(reading)
                                .with_size(SmO2WidgetSize::Standard)
                                .with_history(&self.smo2_history)
                                .show(ui);
                        } else {
                            SmO2Placeholder::not_connected().show(ui);
                        }
                    });
                }

                // T012/6.1: Fan control panel (collapsible)
                // T012/6.2: Actions from the panel are stored in pending_fan_action
                // and processed by the app via take_pending_fan_action()
                if self.mqtt_enabled && !self.fan_states.is_empty() {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - 260.0) / 2.0);
                        self.render_fan_control_panel(ui);
                    });
                }

                // T125: Video panel (togglable scenic video display)
                if self.video_enabled && self.video_panel_visible {
                    ui.add_space(8.0);
                    self.render_video_panel(ui);
                }

                // Spacer
                ui.add_space(ui.available_height() - 60.0);

                // Bottom controls
                if let Some(screen) = self.render_bottom_controls(ui) {
                    next_screen = Some(screen);
                }
            });
        }

        // End ride confirmation dialog
        if self.show_end_dialog {
            if let Some(screen) = self.render_end_dialog(ui) {
                next_screen = Some(screen);
            }
        }

        next_screen
    }

    /// Render the top bar with ride info and controls.
    fn render_top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            // Ride mode indicator
            let mode_text = match self.mode {
                RideMode::FreeRide => "Free Ride",
                RideMode::Workout => "Workout",
                RideMode::World3D => "3D World",
            };
            ui.label(RichText::new(mode_text).size(18.0).strong());

            // Recording status
            let (status_icon, status_color) = match self.recording_status {
                RecordingStatus::Recording if !self.is_paused => {
                    ("●", Color32::from_rgb(234, 67, 53)) // Red = recording
                }
                RecordingStatus::Recording if self.is_paused => {
                    ("❚❚", Color32::from_rgb(251, 188, 4)) // Yellow = paused
                }
                RecordingStatus::Paused => ("❚❚", Color32::from_rgb(251, 188, 4)),
                _ => ("○", Color32::GRAY),
            };
            ui.label(RichText::new(status_icon).color(status_color));

            // T009-3.5: Inline sensor connection quality indicator
            if self.connection_quality_state.should_show() {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                InlineHudSensorStatus::from_state(self.connection_quality_state.clone()).show(ui);
            }

            // MQTT/Fan control status indicator
            if self.mqtt_enabled {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                self.render_mqtt_status_inline(ui);
            }

            // T099: Weather widget (compact, in top bar)
            if self.weather_enabled {
                ui.add_space(8.0);
                if let Some(ref weather) = self.weather_data {
                    WeatherWidget::new(weather, self.weather_units)
                        .with_size(WeatherWidgetSize::Compact)
                        .with_feels_like(false)
                        .show(ui);
                } else {
                    WeatherPlaceholder::loading()
                        .with_size(WeatherWidgetSize::Compact)
                        .show(ui);
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Full-screen button
                if ui.button("⛶ Full Screen").clicked() {
                    self.full_screen_mode = true;
                }
                ui.label(RichText::new("(F)").weak().small());

                ui.separator();

                // Pause/Resume button
                let pause_text = if self.is_paused {
                    "▶ Resume"
                } else {
                    "❚❚ Pause"
                };
                if ui.button(pause_text).clicked() {
                    self.is_paused = !self.is_paused;
                }

                ui.label(RichText::new("(Space)").weak().small());
            });
        });

        ui.separator();
    }

    /// Render the main metrics (large display).
    fn render_main_metrics(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 600.0) / 2.0);

            // Power (primary metric)
            let power_color = self
                .metrics
                .power_zone
                .map(zone_colors::power_zone_color)
                .unwrap_or(Color32::WHITE);

            MetricDisplay::power(self.metrics.power_instant)
                .with_size(MetricSize::Large)
                .with_zone_color(power_color)
                .show(ui);

            ui.add_space(32.0);

            // Heart Rate
            let hr_color = self
                .metrics
                .hr_zone
                .map(zone_colors::hr_zone_color)
                .unwrap_or(Color32::WHITE);

            MetricDisplay::heart_rate(self.metrics.heart_rate)
                .with_size(MetricSize::Large)
                .with_zone_color(hr_color)
                .show(ui);

            ui.add_space(32.0);

            // Cadence (smoothed 3s average with fallback to raw)
            MetricDisplay::cadence(self.metrics.cadence_3s_avg.or(self.metrics.cadence))
                .with_size(MetricSize::Large)
                .show(ui);
        });
    }

    /// Render the secondary metrics row.
    fn render_secondary_metrics(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 700.0) / 2.0);

            // Duration
            MetricDisplay::duration(self.elapsed_seconds)
                .with_size(MetricSize::Medium)
                .show(ui);

            ui.add_space(16.0);

            // Distance
            MetricDisplay::distance(self.metrics.distance)
                .with_size(MetricSize::Medium)
                .show(ui);

            ui.add_space(16.0);

            // Speed
            MetricDisplay::speed(self.metrics.speed)
                .with_size(MetricSize::Medium)
                .show(ui);

            ui.add_space(16.0);

            // 3s Power Average
            MetricDisplay::new(
                self.metrics
                    .power_3s_avg
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "--".to_string()),
                "W",
                "3s Avg",
            )
            .with_size(MetricSize::Medium)
            .show(ui);

            ui.add_space(16.0);

            // Calories
            MetricDisplay::new(self.metrics.calories.to_string(), "kcal", "Calories")
                .with_size(MetricSize::Medium)
                .show(ui);
        });

        // Third row: NP, TSS, IF (if available)
        if self.metrics.normalized_power.is_some() {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 400.0) / 2.0);

                // Normalized Power
                if let Some(np) = self.metrics.normalized_power {
                    MetricDisplay::new(np.to_string(), "W", "NP")
                        .with_size(MetricSize::Small)
                        .show(ui);
                }

                ui.add_space(16.0);

                // TSS
                if let Some(tss) = self.metrics.tss {
                    MetricDisplay::new(format!("{:.0}", tss), "", "TSS")
                        .with_size(MetricSize::Small)
                        .show(ui);
                }

                ui.add_space(16.0);

                // Intensity Factor
                if let Some(if_val) = self.metrics.intensity_factor {
                    MetricDisplay::new(format!("{:.2}", if_val), "", "IF")
                        .with_size(MetricSize::Small)
                        .show(ui);
                }
            });
        }

        // T112: Sweet Spot zone indicator
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 200.0) / 2.0);
            self.render_sweet_spot_indicator(ui);
        });
    }

    /// Render the bottom control buttons.
    fn render_bottom_controls(&mut self, ui: &mut Ui) -> Option<Screen> {
        let next_screen = None;

        ui.separator();

        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 200.0) / 2.0);

            if ui
                .add_sized(
                    Vec2::new(200.0, 48.0),
                    egui::Button::new(RichText::new("End Ride").size(18.0))
                        .fill(Color32::from_rgb(234, 67, 53)),
                )
                .clicked()
            {
                self.show_end_dialog = true;
            }
        });

        next_screen
    }

    /// Render the end ride confirmation dialog.
    fn render_end_dialog(&mut self, ui: &mut Ui) -> Option<Screen> {
        let mut next_screen = None;

        egui::Window::new("End Ride?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ui.ctx(), |ui| {
                ui.set_min_size(Vec2::new(300.0, 150.0));

                ui.vertical_centered(|ui| {
                    ui.add_space(16.0);

                    ui.label("Are you sure you want to end this ride?");

                    ui.add_space(8.0);

                    // Show ride summary
                    let duration_min = self.elapsed_seconds / 60;
                    let distance_km = self.metrics.distance / 1000.0;
                    ui.label(
                        RichText::new(format!(
                            "Duration: {}:{:02} | Distance: {:.1} km",
                            duration_min,
                            self.elapsed_seconds % 60,
                            distance_km
                        ))
                        .weak(),
                    );

                    ui.add_space(24.0);

                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            self.show_end_dialog = false;
                        }

                        ui.add_space(16.0);

                        if ui.button("Discard").clicked() {
                            self.show_end_dialog = false;
                            next_screen = Some(Screen::Home);
                        }

                        ui.add_space(16.0);

                        if ui
                            .add(
                                egui::Button::new("Save & End")
                                    .fill(Color32::from_rgb(52, 168, 83)),
                            )
                            .clicked()
                        {
                            self.show_end_dialog = false;
                            // TODO: Save the ride
                            next_screen = Some(Screen::RideSummary);
                        }
                    });
                });
            });

        next_screen
    }

    /// Render the workout progress bar and current segment info.
    fn render_workout_progress(&self, ui: &mut Ui) {
        let frame = egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .inner_margin(12.0)
            .corner_radius(4.0);

        frame.show(ui, |ui| {
            ui.set_min_width(ui.available_width());

            if let Some(ref workout) = self.workout {
                // Workout name and overall progress
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&workout.name).strong());

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let total_elapsed = self.elapsed_seconds;
                        let total_duration = workout.total_duration_seconds;
                        let overall_progress = total_elapsed as f32 / total_duration.max(1) as f32;
                        ui.label(format!(
                            "{:.0}% complete",
                            (overall_progress * 100.0).min(100.0)
                        ));
                    });
                });

                ui.add_space(4.0);

                // Overall progress bar
                let total_progress =
                    self.elapsed_seconds as f32 / workout.total_duration_seconds.max(1) as f32;
                let progress_bar = egui::ProgressBar::new(total_progress.min(1.0))
                    .fill(Color32::from_rgb(66, 133, 244));
                ui.add(progress_bar);

                ui.add_space(8.0);

                // Current segment info
                if let Some(ref progress) = self.segment_progress {
                    ui.horizontal(|ui| {
                        // Segment type
                        let segment_name = self
                            .current_segment_type
                            .map(|t| format!("{}", t))
                            .unwrap_or_else(|| "Segment".to_string());
                        ui.label(RichText::new(segment_name).size(16.0));

                        ui.separator();

                        // Target power
                        if let Some(target) = self.target_power {
                            let offset_str = if self.power_offset != 0 {
                                format!(" ({:+}W)", self.power_offset)
                            } else {
                                String::new()
                            };
                            ui.label(
                                RichText::new(format!("Target: {}W{}", target, offset_str))
                                    .size(16.0)
                                    .color(Color32::from_rgb(251, 188, 4)),
                            );
                        }

                        ui.separator();

                        // Time remaining in segment
                        let remaining_min = progress.remaining_seconds / 60;
                        let remaining_sec = progress.remaining_seconds % 60;
                        ui.label(
                            RichText::new(format!(
                                "{}:{:02} remaining",
                                remaining_min, remaining_sec
                            ))
                            .size(16.0),
                        );
                    });

                    // Segment progress bar
                    let segment_bar = egui::ProgressBar::new(progress.progress)
                        .fill(Color32::from_rgb(52, 168, 83));
                    ui.add(segment_bar);

                    // Text event message
                    if let Some(ref text) = self.text_event {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(text)
                                .size(14.0)
                                .italics()
                                .color(Color32::from_rgb(251, 188, 4)),
                        );
                    }
                }
            }
        });
    }

    /// Render workout-specific controls (skip, extend, power adjustment).
    fn render_workout_controls(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 400.0) / 2.0);

            // Skip segment button
            if ui.button("⏭ Skip Segment").clicked() {
                // Signal to app to skip segment (handled in app.rs)
            }

            ui.add_space(8.0);

            // Extend segment button
            if ui.button("+30s").clicked() {
                // Signal to app to extend segment
            }

            ui.add_space(16.0);
            ui.separator();
            ui.add_space(16.0);

            // Power adjustment
            ui.label("Power:");

            if ui.button("-5W").clicked() {
                self.power_offset -= 5;
            }

            ui.label(RichText::new(format!("{:+}W", self.power_offset)).color(
                if self.power_offset == 0 {
                    Color32::GRAY
                } else if self.power_offset > 0 {
                    Color32::from_rgb(52, 168, 83)
                } else {
                    Color32::from_rgb(234, 67, 53)
                },
            ));

            if ui.button("+5W").clicked() {
                self.power_offset += 5;
            }

            if self.power_offset != 0 && ui.button("Reset").clicked() {
                self.power_offset = 0;
            }

            ui.add_space(8.0);
            ui.label(RichText::new("(+/- keys)").weak().small());
        });
    }

    /// Render the full-screen mode with only essential metrics.
    fn render_full_screen_mode(&mut self, ui: &mut Ui) {
        // Fill background
        let rect = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);

        ui.vertical_centered(|ui| {
            // Small hint at top
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    if ui.button("Exit Full Screen (F/Esc)").clicked() {
                        self.full_screen_mode = false;
                    }

                    // Pause indicator
                    if self.is_paused {
                        ui.label(
                            RichText::new("PAUSED")
                                .color(Color32::from_rgb(251, 188, 4))
                                .size(14.0),
                        );
                    } else {
                        ui.label(RichText::new("●").color(Color32::from_rgb(234, 67, 53)));
                    }

                    // T009-3.5: Connection quality indicator in full-screen mode
                    if self.connection_quality_state.should_show() {
                        ui.add_space(12.0);
                        InlineHudSensorStatus::from_state(self.connection_quality_state.clone())
                            .show(ui);
                    }

                    // MQTT/Fan control status indicator in full-screen mode
                    if self.mqtt_enabled {
                        ui.add_space(12.0);
                        self.render_mqtt_status_compact(ui);
                    }

                    // T012/6.1: Fan speed indicator in full-screen mode
                    if self.mqtt_enabled && !self.fan_states.is_empty() {
                        ui.add_space(12.0);
                        self.render_fan_control_compact(ui);
                    }
                });
            });

            // Center the main metrics vertically
            let available_height = ui.available_height();
            let metrics_height = 300.0; // Approximate height of metrics
            ui.add_space((available_height - metrics_height) / 2.0);

            // Large power display (primary metric)
            let power_color = self
                .metrics
                .power_zone
                .map(zone_colors::power_zone_color)
                .unwrap_or(Color32::WHITE);

            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 800.0) / 2.0);

                // Power - extra large
                ui.vertical(|ui| {
                    ui.label(RichText::new("POWER").size(16.0).weak());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(
                                self.metrics
                                    .power_instant
                                    .map(|p| p.to_string())
                                    .unwrap_or_else(|| "--".to_string()),
                            )
                            .size(96.0)
                            .color(power_color)
                            .strong(),
                        );
                        ui.label(RichText::new("W").size(32.0).weak());
                    });
                });

                ui.add_space(48.0);

                // Heart Rate
                let hr_color = self
                    .metrics
                    .hr_zone
                    .map(zone_colors::hr_zone_color)
                    .unwrap_or(Color32::WHITE);

                ui.vertical(|ui| {
                    ui.label(RichText::new("HR").size(16.0).weak());
                    ui.horizontal(|ui| {
                        let hr_text = self
                            .metrics
                            .heart_rate
                            .map(|hr| hr.to_string())
                            .unwrap_or_else(|| "--".to_string());
                        ui.label(RichText::new(hr_text).size(96.0).color(hr_color).strong());
                        ui.label(RichText::new("bpm").size(32.0).weak());
                    });
                });

                ui.add_space(48.0);

                // Cadence (smoothed with raw fallback)
                ui.vertical(|ui| {
                    ui.label(RichText::new("CADENCE").size(16.0).weak());
                    ui.horizontal(|ui| {
                        let cad_text = self
                            .metrics
                            .cadence_3s_avg
                            .or(self.metrics.cadence)
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "--".to_string());
                        ui.label(RichText::new(cad_text).size(96.0).strong());
                        ui.label(RichText::new("rpm").size(32.0).weak());
                    });
                });
            });

            ui.add_space(24.0);

            // Workout info if in workout mode
            if self.mode == RideMode::Workout {
                if let Some(target) = self.target_power {
                    let offset_str = if self.power_offset != 0 {
                        format!(" ({:+})", self.power_offset)
                    } else {
                        String::new()
                    };
                    ui.label(
                        RichText::new(format!("Target: {}W{}", target, offset_str))
                            .size(32.0)
                            .color(Color32::from_rgb(251, 188, 4)),
                    );
                }

                if let Some(ref progress) = self.segment_progress {
                    let remaining_min = progress.remaining_seconds / 60;
                    let remaining_sec = progress.remaining_seconds % 60;
                    ui.label(
                        RichText::new(format!("{}:{:02} remaining", remaining_min, remaining_sec))
                            .size(24.0),
                    );
                }
            }

            // Duration at bottom
            ui.add_space(24.0);
            let hours = self.elapsed_seconds / 3600;
            let minutes = (self.elapsed_seconds % 3600) / 60;
            let seconds = self.elapsed_seconds % 60;
            let duration_str = if hours > 0 {
                format!("{}:{:02}:{:02}", hours, minutes, seconds)
            } else {
                format!("{}:{:02}", minutes, seconds)
            };
            ui.label(RichText::new(duration_str).size(48.0).weak());
        });
    }

    /// Set the dashboard layout from configuration.
    pub fn set_dashboard_layout(&mut self, layout: DashboardLayout) {
        self.dashboard_layout = layout;
    }

    /// Render a single metric based on its type.
    fn render_metric(&self, ui: &mut Ui, metric_type: MetricType, size: MetricSize) {
        match metric_type {
            MetricType::Power => {
                let power_color = self
                    .metrics
                    .power_zone
                    .map(zone_colors::power_zone_color)
                    .unwrap_or(Color32::WHITE);
                MetricDisplay::power(self.metrics.power_instant)
                    .with_size(size)
                    .with_zone_color(power_color)
                    .show(ui);
            }
            MetricType::Power3s => {
                MetricDisplay::new(
                    self.metrics
                        .power_3s_avg
                        .map(|p| p.to_string())
                        .unwrap_or_else(|| "--".to_string()),
                    "W",
                    "3s Avg",
                )
                .with_size(size)
                .show(ui);
            }
            MetricType::HeartRate => {
                let hr_color = self
                    .metrics
                    .hr_zone
                    .map(zone_colors::hr_zone_color)
                    .unwrap_or(Color32::WHITE);
                MetricDisplay::heart_rate(self.metrics.heart_rate)
                    .with_size(size)
                    .with_zone_color(hr_color)
                    .show(ui);
            }
            MetricType::Cadence => {
                MetricDisplay::cadence(self.metrics.cadence)
                    .with_size(size)
                    .show(ui);
            }
            MetricType::Cadence3s => {
                MetricDisplay::cadence_3s(self.metrics.cadence_3s_avg)
                    .with_size(size)
                    .show(ui);
            }
            MetricType::Cadence10s => {
                MetricDisplay::cadence_10s(self.metrics.cadence_10s_avg)
                    .with_size(size)
                    .show(ui);
            }
            MetricType::Speed => {
                MetricDisplay::speed(self.metrics.speed)
                    .with_size(size)
                    .show(ui);
            }
            MetricType::Distance => {
                MetricDisplay::distance(self.metrics.distance)
                    .with_size(size)
                    .show(ui);
            }
            MetricType::Duration => {
                MetricDisplay::duration(self.elapsed_seconds)
                    .with_size(size)
                    .show(ui);
            }
            MetricType::Calories => {
                MetricDisplay::new(self.metrics.calories.to_string(), "kcal", "Calories")
                    .with_size(size)
                    .show(ui);
            }
            MetricType::NormalizedPower => {
                if let Some(np) = self.metrics.normalized_power {
                    MetricDisplay::new(np.to_string(), "W", "NP")
                        .with_size(size)
                        .show(ui);
                } else {
                    MetricDisplay::new("--".to_string(), "W", "NP")
                        .with_size(size)
                        .show(ui);
                }
            }
            MetricType::Tss => {
                if let Some(tss) = self.metrics.tss {
                    MetricDisplay::new(format!("{:.0}", tss), "", "TSS")
                        .with_size(size)
                        .show(ui);
                } else {
                    MetricDisplay::new("--".to_string(), "", "TSS")
                        .with_size(size)
                        .show(ui);
                }
            }
            MetricType::IntensityFactor => {
                if let Some(if_val) = self.metrics.intensity_factor {
                    MetricDisplay::new(format!("{:.2}", if_val), "", "IF")
                        .with_size(size)
                        .show(ui);
                } else {
                    MetricDisplay::new("--".to_string(), "", "IF")
                        .with_size(size)
                        .show(ui);
                }
            }
            MetricType::PowerZone => {
                let zone_str = self
                    .metrics
                    .power_zone
                    .map(|z| format!("Z{}", z))
                    .unwrap_or_else(|| "--".to_string());
                let zone_color = self
                    .metrics
                    .power_zone
                    .map(zone_colors::power_zone_color)
                    .unwrap_or(Color32::GRAY);
                MetricDisplay::new(zone_str, "", "Power Zone")
                    .with_size(size)
                    .with_zone_color(zone_color)
                    .show(ui);
            }
            MetricType::HrZone => {
                let zone_str = self
                    .metrics
                    .hr_zone
                    .map(|z| format!("Z{}", z))
                    .unwrap_or_else(|| "--".to_string());
                let zone_color = self
                    .metrics
                    .hr_zone
                    .map(zone_colors::hr_zone_color)
                    .unwrap_or(Color32::GRAY);
                MetricDisplay::new(zone_str, "", "HR Zone")
                    .with_size(size)
                    .with_zone_color(zone_color)
                    .show(ui);
            }
            MetricType::CadenceZone => {
                let zone_str = self
                    .metrics
                    .cadence_zone
                    .map(|z| format!("Z{}", z))
                    .unwrap_or_else(|| "--".to_string());
                MetricDisplay::new(zone_str, "", "Cadence Zone")
                    .with_size(size)
                    .show(ui);
            }
        }
    }

    /// Render metrics from a configurable layout.
    #[allow(dead_code)]
    fn render_configurable_metrics(&self, ui: &mut Ui) {
        // Primary metrics (large)
        ui.horizontal(|ui| {
            let layout = &self.dashboard_layout;
            let metric_count = layout.primary_metrics.len();
            let total_width = (metric_count as f32) * 180.0 + ((metric_count - 1) as f32 * 32.0);
            ui.add_space((ui.available_width() - total_width) / 2.0);

            for (i, metric) in layout.primary_metrics.iter().enumerate() {
                self.render_metric(ui, *metric, MetricSize::Large);
                if i < layout.primary_metrics.len() - 1 {
                    ui.add_space(32.0);
                }
            }
        });

        ui.add_space(16.0);

        // Secondary metrics (medium)
        ui.horizontal(|ui| {
            let layout = &self.dashboard_layout;
            let metric_count = layout.secondary_metrics.len();
            let total_width = (metric_count as f32) * 120.0 + ((metric_count - 1) as f32 * 16.0);
            ui.add_space((ui.available_width() - total_width) / 2.0);

            for (i, metric) in layout.secondary_metrics.iter().enumerate() {
                self.render_metric(ui, *metric, MetricSize::Medium);
                if i < layout.secondary_metrics.len() - 1 {
                    ui.add_space(16.0);
                }
            }
        });

        // Tertiary metrics (small) - only if any exist
        if !self.dashboard_layout.tertiary_metrics.is_empty() {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                let layout = &self.dashboard_layout;
                let metric_count = layout.tertiary_metrics.len();
                let total_width = (metric_count as f32) * 80.0 + ((metric_count - 1) as f32 * 16.0);
                ui.add_space((ui.available_width() - total_width) / 2.0);

                for (i, metric) in layout.tertiary_metrics.iter().enumerate() {
                    self.render_metric(ui, *metric, MetricSize::Small);
                    if i < layout.tertiary_metrics.len() - 1 {
                        ui.add_space(16.0);
                    }
                }
            });
        }
    }

    /// Check if current power is in Sweet Spot zone (88-94% FTP).
    ///
    /// T112: Add live Sweet Spot zone indicator to ride screen.
    pub fn is_in_sweet_spot(&self) -> bool {
        if let Some(power) = self.metrics.power_instant {
            let recommender = SweetSpotRecommender::new(self.ftp);
            let (min, max) = recommender
                .zone_power_range(crate::metrics::analytics::sweet_spot::IntensityZone::SweetSpot);
            power >= min && power <= max
        } else {
            false
        }
    }

    /// Get Sweet Spot zone power range.
    pub fn sweet_spot_range(&self) -> (u16, u16) {
        let recommender = SweetSpotRecommender::new(self.ftp);
        recommender
            .zone_power_range(crate::metrics::analytics::sweet_spot::IntensityZone::SweetSpot)
    }

    /// Render the Sweet Spot zone indicator.
    ///
    /// Shows a visual indicator when rider is in the Sweet Spot zone.
    pub fn render_sweet_spot_indicator(&self, ui: &mut Ui) {
        let (min, max) = self.sweet_spot_range();
        let in_sweet_spot = self.is_in_sweet_spot();

        ui.horizontal(|ui| {
            // Sweet Spot indicator badge
            let (bg_color, text_color, icon) = if in_sweet_spot {
                (
                    Color32::from_rgb(255, 140, 0), // Orange background when in zone
                    Color32::WHITE,
                    "●",
                )
            } else {
                (ui.visuals().faint_bg_color, Color32::GRAY, "○")
            };

            let frame = egui::Frame::new()
                .fill(bg_color)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .corner_radius(4.0);

            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon).color(text_color));
                    ui.label(RichText::new("Sweet Spot").color(text_color).strong());
                    ui.label(
                        RichText::new(format!("{}-{}W", min, max))
                            .color(text_color)
                            .small(),
                    );
                });
            });
        });
    }

    /// Set the athlete's FTP for Sweet Spot calculations.
    pub fn set_ftp(&mut self, ftp: u16) {
        self.ftp = ftp;
    }

    /// T043: Set the current route gradient for incline controller.
    ///
    /// This is typically called from World3D updates with the route gradient.
    pub fn set_gradient(&mut self, gradient: f32) {
        self.current_gradient = gradient;
    }

    /// T043: Get the current route gradient.
    pub fn get_gradient(&self) -> f32 {
        self.current_gradient
    }

    /// T052: Update cycling dynamics data.
    pub fn update_dynamics(&mut self, data: Option<CyclingDynamicsData>) {
        self.dynamics_data = data;
    }

    /// T052: Update cycling dynamics session averages.
    pub fn update_dynamics_averages(&mut self, averages: DynamicsAverages) {
        self.dynamics_averages = averages;
    }

    /// T052: Toggle dynamics panel visibility.
    pub fn toggle_dynamics_panel(&mut self) {
        self.show_dynamics_panel = !self.show_dynamics_panel;
    }

    /// T091: Set the current view mode.
    ///
    /// Called by HID button actions to switch between different ride screen views.
    pub fn set_view(&mut self, view: RideView) {
        tracing::debug!("Switching ride view to {:?}", view);
        self.current_view = view;
    }

    /// T091: Get the current view mode.
    pub fn get_view(&self) -> RideView {
        self.current_view
    }

    /// T091: Switch to metrics view.
    pub fn show_metrics_view(&mut self) {
        self.set_view(RideView::Metrics);
    }

    /// T091: Switch to map view.
    pub fn show_map_view(&mut self) {
        self.set_view(RideView::Map);
    }

    /// T091: Switch to workout view.
    ///
    /// This is only meaningful when a workout is active.
    pub fn show_workout_view(&mut self) {
        if self.mode == RideMode::Workout {
            self.set_view(RideView::Workout);
        } else {
            tracing::debug!("Cannot switch to workout view: no active workout");
        }
    }

    /// T091: Toggle fullscreen mode.
    ///
    /// Called by HID button actions to toggle fullscreen.
    pub fn toggle_fullscreen(&mut self) {
        self.full_screen_mode = !self.full_screen_mode;
        tracing::debug!("Fullscreen mode: {}", self.full_screen_mode);
    }

    /// T052: Render cycling dynamics panel.
    ///
    /// Shows L/R power balance visualization and extended metrics
    /// when dynamics data is available from the power meter.
    fn render_dynamics_panel(&self, ui: &mut Ui) {
        // Only show if we have dynamics data or user wants to see the panel
        if !self.show_dynamics_panel {
            return;
        }

        // Check if we have meaningful dynamics data
        let has_dynamics = self
            .dynamics_data
            .as_ref()
            .is_some_and(|d| d.balance.left_percent != 50.0 || d.balance.right_percent != 50.0);

        if !has_dynamics && self.dynamics_data.is_none() {
            return;
        }

        let frame = egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .inner_margin(8.0)
            .corner_radius(4.0);

        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Power Balance").size(14.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Show session average if available
                    let avg = &self.dynamics_averages;
                    if avg.avg_left_balance != 50.0 || avg.avg_right_balance != 50.0 {
                        ui.label(
                            RichText::new(format!(
                                "Avg: {:.0}/{:.0}",
                                avg.avg_left_balance, avg.avg_right_balance
                            ))
                            .size(11.0)
                            .weak(),
                        );
                    }
                });
            });

            ui.add_space(4.0);

            // Compact balance bar for inline display
            if let Some(ref data) = self.dynamics_data {
                BalanceBar::new(data.balance.left_percent, data.balance.right_percent)
                    .with_size(ui.available_width().min(200.0), 20.0)
                    .show(ui);

                // Show extended metrics if available
                let smoothness = &data.smoothness;
                let torque = &data.torque_effectiveness;

                if smoothness.combined_percent > 0.0 || torque.combined_percent > 0.0 {
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        // Pedal smoothness
                        if smoothness.combined_percent > 0.0 {
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Smoothness").size(10.0).weak());
                                ui.label(format!(
                                    "L:{:.0}% R:{:.0}%",
                                    smoothness.left_percent, smoothness.right_percent
                                ));
                            });

                            ui.add_space(16.0);
                        }

                        // Torque effectiveness
                        if torque.combined_percent > 0.0 {
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Torque Eff.").size(10.0).weak());
                                ui.label(format!(
                                    "L:{:.0}% R:{:.0}%",
                                    torque.left_percent, torque.right_percent
                                ));
                            });
                        }
                    });
                }
            } else {
                // Show placeholder when no data
                ui.label(
                    RichText::new("Waiting for dynamics data...")
                        .weak()
                        .italics(),
                );
            }
        });
    }

    /// T125: Render video panel for scenic ride video display.
    ///
    /// Shows the video frame synchronized to ride speed, with playback controls
    /// and status information. The video panel can be toggled on/off during a ride.
    fn render_video_panel(&mut self, ui: &mut Ui) {
        let available_width = ui.available_width();
        let panel_width = (available_width * 0.6).clamp(400.0, 800.0);
        let panel_height = panel_width * 9.0 / 16.0; // 16:9 aspect ratio

        ui.horizontal(|ui| {
            ui.add_space((available_width - panel_width) / 2.0);

            let frame = egui::Frame::new()
                .fill(Color32::BLACK)
                .inner_margin(0.0)
                .corner_radius(8.0)
                .stroke(egui::Stroke::new(1.0_f32, Color32::from_gray(60)));

            frame.show(ui, |ui| {
                ui.set_min_size(Vec2::new(panel_width, panel_height));

                // Update texture if we have a new frame
                if let Some(ref video_frame) = self.video_frame {
                    self.video_texture_manager
                        .update_frame(ui.ctx(), video_frame);
                }

                // Render video frame or placeholder
                if let Some(handle) = self.video_texture_manager.get_handle() {
                    // Render the video texture
                    let image_size = egui::vec2(panel_width, panel_height);
                    let image = egui::Image::new((handle.texture_id(), image_size))
                        .fit_to_exact_size(image_size);
                    ui.add(image);
                } else {
                    // No video frame available - show placeholder
                    ui.vertical_centered(|ui| {
                        ui.add_space(panel_height / 2.0 - 30.0);
                        ui.label(RichText::new("🎬").size(48.0).color(Color32::from_gray(80)));
                        ui.label(
                            RichText::new("No video loaded")
                                .size(14.0)
                                .color(Color32::from_gray(100)),
                        );
                    });
                }

                // Overlay with playback info
                let overlay_rect = ui.min_rect();
                let painter = ui.painter();

                // Speed indicator (bottom-left)
                let speed_text = if self.video_paused {
                    "⏸ Paused".to_string()
                } else {
                    format!("▶ {:.1}x", self.video_playback_speed)
                };
                let speed_pos = overlay_rect.left_bottom() + egui::vec2(8.0, -8.0);
                painter.text(
                    speed_pos,
                    egui::Align2::LEFT_BOTTOM,
                    speed_text,
                    egui::FontId::proportional(12.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 200),
                );

                // Toggle button indicator (bottom-right)
                let toggle_text = "V: toggle video";
                let toggle_pos = overlay_rect.right_bottom() + egui::vec2(-8.0, -8.0);
                painter.text(
                    toggle_pos,
                    egui::Align2::RIGHT_BOTTOM,
                    toggle_text,
                    egui::FontId::proportional(10.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 120),
                );
            });
        });

        // Handle keyboard shortcut to toggle video panel
        if ui.input(|i| i.key_pressed(egui::Key::V)) {
            self.video_panel_visible = !self.video_panel_visible;
        }
    }

    /// Render inline MQTT/fan control status indicator.
    ///
    /// Shows a compact status indicator in the top bar displaying
    /// the current MQTT connection state for fan control.
    fn render_mqtt_status_inline(&self, ui: &mut Ui) {
        let icon = self.mqtt_status_icon();
        let text = self.mqtt_status_text();
        let color = self.mqtt_status_color();

        ui.horizontal(|ui| {
            ui.label(RichText::new(icon).size(14.0).color(color));
            ui.label(RichText::new(text).size(12.0).color(color));
        });
    }

    /// Render compact MQTT status for full-screen mode.
    ///
    /// Shows a minimal status indicator suitable for full-screen display
    /// without cluttering the interface.
    fn render_mqtt_status_compact(&self, ui: &mut Ui) {
        let icon = self.mqtt_status_icon();
        let color = self.mqtt_status_color();

        // Only show non-connected states as compact indicator in full-screen
        // Connected state can be more subtle
        let show_text = !matches!(
            self.mqtt_connection_state,
            Some(MqttConnectionState::Connected)
        );

        ui.horizontal(|ui| {
            ui.label(RichText::new(icon).size(12.0).color(color));
            if show_text {
                ui.label(
                    RichText::new(self.mqtt_status_text())
                        .size(10.0)
                        .color(color),
                );
            }
        });
    }

    /// T012/6.1: Render collapsible fan control panel.
    ///
    /// Shows current fan speed, mode indicator, and manual override slider
    /// when the panel is expanded. The header is always visible when MQTT
    /// is enabled and connected, allowing users to expand/collapse the panel.
    ///
    /// T012/6.2: Actions are stored in pending_fan_action and can be retrieved
    /// via take_pending_fan_action() for the app to process.
    pub fn render_fan_control_panel(&mut self, ui: &mut Ui) {
        // Only show if MQTT is enabled and we have fan states
        if !self.mqtt_enabled || self.fan_states.is_empty() {
            return;
        }

        let mut action = None;

        let frame = egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .inner_margin(8.0)
            .corner_radius(4.0);

        frame.show(ui, |ui| {
            ui.set_min_width(220.0);

            // Collapsible header
            ui.horizontal(|ui| {
                // Expand/collapse toggle button
                let toggle_icon = if self.fan_control_panel_expanded {
                    "▼"
                } else {
                    "▶"
                };
                if ui
                    .add(egui::Button::new(RichText::new(toggle_icon).size(10.0)).frame(false))
                    .clicked()
                {
                    self.fan_control_panel_expanded = !self.fan_control_panel_expanded;
                }

                // Fan icon and title
                ui.label(RichText::new("🌀").size(14.0));
                ui.label(RichText::new("Fan Control").size(14.0).strong());

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Current speed display
                    let speed = self.get_current_fan_speed();
                    let speed_color = self.fan_speed_color(speed);
                    ui.label(
                        RichText::new(format!("{}%", speed))
                            .size(14.0)
                            .strong()
                            .color(speed_color),
                    );

                    // Mode indicator (Auto/Manual)
                    let (mode_text, mode_color) = if self.is_fan_auto_mode() {
                        ("AUTO", Color32::from_rgb(52, 168, 83)) // Green
                    } else {
                        ("MANUAL", Color32::from_rgb(251, 188, 4)) // Yellow
                    };
                    ui.label(RichText::new(mode_text).size(10.0).color(mode_color));
                });
            });

            // Expanded content with slider and controls
            if self.fan_control_panel_expanded {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                // Speed slider
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Speed:").size(12.0));

                    // Slider for manual speed control
                    let mut speed = self.manual_speed_value as f32;
                    let slider_response = ui.add(
                        egui::Slider::new(&mut speed, 0.0..=100.0)
                            .step_by(5.0)
                            .suffix("%")
                            .clamping(egui::SliderClamping::Always),
                    );

                    // Update value and check for changes
                    let new_speed = speed as u8;
                    if new_speed != self.manual_speed_value {
                        self.manual_speed_value = new_speed;
                    }

                    // Trigger speed change when slider is released
                    if slider_response.drag_stopped() || slider_response.lost_focus() {
                        if let Some(id) = self.selected_fan_id {
                            action = Some(FanControlAction::SetSpeed {
                                fan_id: id,
                                speed: new_speed,
                            });
                        }
                    }
                });

                ui.add_space(4.0);

                // Speed preset buttons
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Quick:").size(11.0).weak());

                    for (label, speed) in [
                        ("Off", 0),
                        ("Low", 25),
                        ("Med", 50),
                        ("High", 75),
                        ("Max", 100),
                    ] {
                        if ui
                            .add(
                                egui::Button::new(RichText::new(label).size(10.0))
                                    .min_size(Vec2::new(36.0, 20.0)),
                            )
                            .clicked()
                        {
                            self.manual_speed_value = speed;
                            if let Some(id) = self.selected_fan_id {
                                action = Some(FanControlAction::SetSpeed { fan_id: id, speed });
                            }
                        }
                    }
                });

                ui.add_space(4.0);

                // Auto mode toggle button
                ui.horizontal(|ui| {
                    let auto_mode = self.is_fan_auto_mode();
                    let button_text = if auto_mode {
                        "Switch to Manual"
                    } else {
                        "Switch to Auto"
                    };

                    if ui.button(button_text).clicked() {
                        if let Some(id) = self.selected_fan_id {
                            action = Some(FanControlAction::SetAutoMode {
                                fan_id: id,
                                enabled: !auto_mode,
                            });
                        }
                    }

                    // Show current zone if in auto mode
                    if auto_mode {
                        if let Some(state) = self.get_selected_fan_state() {
                            ui.label(
                                RichText::new(format!("Zone {}", state.last_zone))
                                    .size(11.0)
                                    .weak(),
                            );
                        }
                    }
                });

                // Multiple fans selector (if more than one fan)
                if self.fan_states.len() > 1 {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(4.0);

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Fans:").size(11.0).weak());

                        // Show buttons for each fan
                        let fan_ids: Vec<Uuid> = self.fan_states.keys().copied().collect();
                        for (idx, id) in fan_ids.iter().enumerate() {
                            let is_selected = Some(*id) == self.selected_fan_id;
                            let button = egui::Button::new(
                                RichText::new(format!("Fan {}", idx + 1)).size(10.0).color(
                                    if is_selected {
                                        Color32::WHITE
                                    } else {
                                        ui.visuals().text_color()
                                    },
                                ),
                            )
                            .fill(if is_selected {
                                Color32::from_rgb(66, 133, 244)
                            } else {
                                ui.visuals().widgets.inactive.bg_fill
                            });

                            if ui.add(button).clicked() {
                                self.select_fan(*id);
                            }
                        }
                    });
                }

                // Hint for keyboard shortcut
                ui.add_space(4.0);
                ui.label(RichText::new("Press G to toggle panel").size(9.0).weak());
            }
        });

        // T012/6.2: Store the action for the app to retrieve
        if action.is_some() {
            self.pending_fan_action = action;
        }
    }

    /// Get color for fan speed display based on speed percentage.
    fn fan_speed_color(&self, speed: u8) -> Color32 {
        if speed == 0 {
            Color32::GRAY
        } else if speed <= 25 {
            Color32::from_rgb(52, 168, 83) // Green - low
        } else if speed <= 50 {
            Color32::from_rgb(66, 133, 244) // Blue - medium
        } else if speed <= 75 {
            Color32::from_rgb(251, 188, 4) // Yellow - high
        } else {
            Color32::from_rgb(234, 67, 53) // Red - max
        }
    }

    /// T012/6.1: Render compact fan control indicator for full-screen mode.
    ///
    /// Shows just the fan speed in a minimal format suitable for full-screen display.
    fn render_fan_control_compact(&self, ui: &mut Ui) {
        if !self.mqtt_enabled || self.fan_states.is_empty() {
            return;
        }

        let speed = self.get_current_fan_speed();
        let color = self.fan_speed_color(speed);

        ui.horizontal(|ui| {
            ui.label(RichText::new("🌀").size(12.0));
            ui.label(RichText::new(format!("{}%", speed)).size(12.0).color(color));
        });
    }
}

/// Actions that can be triggered from the fan control panel.
///
/// These actions need to be processed by the app to actually
/// communicate with the fan controller.
#[derive(Debug, Clone)]
pub enum FanControlAction {
    /// Set the fan speed to a specific value (0-100%)
    SetSpeed { fan_id: Uuid, speed: u8 },
    /// Toggle auto/manual mode for a fan
    SetAutoMode { fan_id: Uuid, enabled: bool },
}
