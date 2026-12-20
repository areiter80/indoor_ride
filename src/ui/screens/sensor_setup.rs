//! Sensor setup screen: scan for Bluetooth sensors, connect and disconnect them.
//!
//! The screen only renders state and returns what the user asked for; the app does the
//! Bluetooth work and reports back through `add_discovered_sensor`,
//! `update_connection_state`, `set_scanning` and `set_devices_seen`.

use egui::{Color32, RichText, Ui};

use crate::sensors::types::{ConnectionState, DiscoveredSensor, SensorState, SensorType};

use super::Screen;
use crate::ui::widgets::{heading, live};

/// What the user asked for on the sensor setup screen this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SensorSetupAction {
    /// Nothing happened
    None,
    /// Start scanning for sensors
    StartScan,
    /// Stop scanning
    StopScan,
    /// Connect to the sensor with this device ID
    Connect(String),
    /// Disconnect the sensor with this device ID
    Disconnect(String),
    /// Go to another screen
    Navigate(Screen),
}

/// Sensor setup screen state.
#[derive(Default)]
pub struct SensorSetupScreen {
    /// Whether discovery is active
    pub is_scanning: bool,
    /// Sensors found by the current or last scan and not connected
    pub discovered_sensors: Vec<DiscoveredSensor>,
    /// Sensors that are connected or connecting
    pub connected_sensors: Vec<SensorState>,
    /// Bluetooth devices of any kind seen by the current or last scan
    pub devices_seen: usize,
    /// What the connected trainer reported about itself, one line each
    pub trainer_report: Vec<String>,
}

impl SensorSetupScreen {
    /// Create an empty screen.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a sensor found by the scan. A sensor already in the list is updated (its name
    /// can arrive after it is first found); connected sensors are ignored.
    pub fn add_discovered_sensor(&mut self, sensor: DiscoveredSensor) {
        if self
            .connected_sensors
            .iter()
            .any(|s| s.device_id == sensor.device_id)
        {
            return;
        }
        match self
            .discovered_sensors
            .iter_mut()
            .find(|s| s.device_id == sensor.device_id)
        {
            Some(existing) => *existing = sensor,
            None => self.discovered_sensors.push(sensor),
        }
    }

    /// Record a connection state change reported by the sensor manager.
    pub fn update_connection_state(&mut self, device_id: &str, state: ConnectionState) {
        if let Some(sensor) = self
            .connected_sensors
            .iter_mut()
            .find(|s| s.device_id == device_id)
        {
            if state == ConnectionState::Disconnected {
                if matches!(
                    sensor.sensor_type,
                    SensorType::Trainer | SensorType::SmartTrainer
                ) {
                    self.trainer_report.clear();
                }
                self.connected_sensors.retain(|s| s.device_id != device_id);
            } else {
                sensor.connection_state = state;
            }
            return;
        }

        if state == ConnectionState::Disconnected {
            return;
        }

        if let Some(idx) = self
            .discovered_sensors
            .iter()
            .position(|s| s.device_id == device_id)
        {
            let sensor = self.discovered_sensors.remove(idx);
            self.connected_sensors.push(SensorState {
                id: uuid::Uuid::new_v4(),
                device_id: sensor.device_id,
                name: sensor.name,
                sensor_type: sensor.sensor_type,
                protocol: sensor.protocol,
                connection_state: state,
                signal_strength: sensor.signal_strength,
                battery_level: None,
                last_data_at: None,
                is_primary: true,
            });
        }
    }

    /// Set whether scanning is active.
    pub fn set_scanning(&mut self, scanning: bool) {
        self.is_scanning = scanning;
    }

    /// Start a new scan: forget what the last scan found.
    pub fn begin_scan(&mut self) {
        self.is_scanning = true;
        self.devices_seen = 0;
        self.discovered_sensors.clear();
    }

    /// Record how many Bluetooth devices of any kind the scan has seen.
    pub fn set_devices_seen(&mut self, count: usize) {
        self.devices_seen = count;
    }

    /// Show what the trainer reported (empty to hide it).
    pub fn set_trainer_report(&mut self, lines: Vec<String>) {
        self.trainer_report = lines;
    }

    /// Render the screen.
    pub fn show(&mut self, ui: &mut Ui) -> SensorSetupAction {
        let mut action = SensorSetupAction::None;

        ui.horizontal(|ui| {
            if ui.button("⬅ Back").clicked() {
                action = SensorSetupAction::Navigate(Screen::Home);
            }
            heading(ui, "Sensors");
        });
        ui.add_space(8.0);
        ui.label(
            "Close the Wahoo app, Zwift and any other app that might connect to the KICKR \
             before connecting here: only one app can control the trainer.",
        );
        ui.label(
            "For BikeControl's buttons over Bluetooth, keep BikeControl open on the phone \
             with its OpenBikeControl connection on, and turn off its own trainer \
             connection. It shows up here as a controller.",
        );
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            if self.is_scanning {
                if ui.button("Stop scanning").clicked() {
                    action = SensorSetupAction::StopScan;
                }
                ui.spinner();
            } else if ui.button("Scan for sensors").clicked() {
                action = SensorSetupAction::StartScan;
            }
        });

        ui.add_space(16.0);
        ui.label(RichText::new("Connected").strong());
        if self.connected_sensors.is_empty() {
            ui.label("None yet.");
        }
        for sensor in &self.connected_sensors {
            ui.horizontal(|ui| {
                let (text, color) = state_label(sensor.connection_state, ui.visuals());
                live(&ui.label(RichText::new(text).color(color)), false);
                ui.label(format!("{} — {}", sensor.name, sensor.sensor_type));
                if ui.button("Disconnect").clicked() {
                    action = SensorSetupAction::Disconnect(sensor.device_id.clone());
                }
            });
        }

        ui.add_space(16.0);
        ui.label(RichText::new("Found").strong());
        if self.discovered_sensors.is_empty() {
            ui.label(empty_scan_hint(
                self.is_scanning,
                self.devices_seen,
                !self.connected_sensors.is_empty(),
            ));
        }
        for sensor in &self.discovered_sensors {
            ui.horizontal(|ui| {
                ui.label(format!("{} — {}", sensor.name, sensor.sensor_type));
                if let Some(rssi) = sensor.signal_strength {
                    ui.label(RichText::new(format!("{rssi} dBm")).weak());
                }
                if ui.button("Connect").clicked() {
                    action = SensorSetupAction::Connect(sensor.device_id.clone());
                }
            });
        }

        if !self.trainer_report.is_empty() {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("What the trainer reported").strong());
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(self.trainer_report.join("\n"));
                }
            });
            for line in &self.trainer_report {
                ui.label(RichText::new(line).monospace());
            }
        }

        if self.is_scanning || self.devices_seen > 0 {
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "Bluetooth devices seen in this scan: {}",
                    self.devices_seen
                ))
                .weak(),
            );
        }

        action
    }
}

/// What to tell the rider when the scan has found no sensors that aren't already
/// connected.
fn empty_scan_hint(is_scanning: bool, devices_seen: usize, any_connected: bool) -> &'static str {
    match (is_scanning, devices_seen, any_connected) {
        (true, _, _) => "Searching…",
        (false, _, true) => {
            "No other sensors found. To add one, wake it (wear the heart-rate strap) and \
             scan again."
        }
        (false, 0, false) => {
            "No Bluetooth devices were seen at all. Check that Bluetooth is on. On a Mac, \
             allow the app you started this from (Terminal, iTerm or your editor) in System \
             Settings > Privacy & Security > Bluetooth, then restart it and scan again."
        }
        (false, _, false) => {
            "Bluetooth works, but no trainer, heart-rate strap or controller was found. Wake \
             them (pedal, wear the strap, open BikeControl), make sure no other app or device \
             is connected to them, and scan again."
        }
    }
}

/// Short label and colour for a connection state.
fn state_label(state: ConnectionState, visuals: &egui::Visuals) -> (&'static str, Color32) {
    match state {
        ConnectionState::Connected => ("Connected", crate::ui::theme::success_color(visuals)),
        ConnectionState::Connecting => ("Connecting…", visuals.warn_fg_color),
        ConnectionState::Reconnecting => ("Reconnecting…", visuals.warn_fg_color),
        ConnectionState::Disconnected => ("Disconnected", visuals.weak_text_color()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::types::Protocol;
    use std::time::Instant;

    fn found(device_id: &str) -> DiscoveredSensor {
        DiscoveredSensor {
            device_id: device_id.to_string(),
            name: "KICKR".to_string(),
            sensor_type: SensorType::SmartTrainer,
            protocol: Protocol::BleFtms,
            signal_strength: Some(-60),
            last_seen: Instant::now(),
        }
    }

    #[test]
    fn discovered_sensors_are_not_duplicated() {
        let mut screen = SensorSetupScreen::new();
        screen.add_discovered_sensor(found("a"));
        screen.add_discovered_sensor(found("a"));
        assert_eq!(screen.discovered_sensors.len(), 1);
    }

    #[test]
    fn connecting_moves_a_sensor_to_connected_and_disconnect_removes_it() {
        let mut screen = SensorSetupScreen::new();
        screen.add_discovered_sensor(found("a"));

        screen.update_connection_state("a", ConnectionState::Connecting);
        assert!(screen.discovered_sensors.is_empty());
        assert_eq!(screen.connected_sensors.len(), 1);

        screen.update_connection_state("a", ConnectionState::Connected);
        assert_eq!(
            screen.connected_sensors[0].connection_state,
            ConnectionState::Connected
        );

        screen.update_connection_state("a", ConnectionState::Disconnected);
        assert!(screen.connected_sensors.is_empty());
    }

    #[test]
    fn the_trainer_report_goes_when_the_trainer_disconnects() {
        let mut screen = SensorSetupScreen::new();
        screen.add_discovered_sensor(found("a"));
        screen.update_connection_state("a", ConnectionState::Connected);
        screen.set_trainer_report(vec!["Power range (0x2AD8): 0 to 2000 W".to_string()]);

        screen.update_connection_state("a", ConnectionState::Disconnected);
        assert!(screen.trainer_report.is_empty());
    }

    #[test]
    fn a_connected_sensor_found_again_is_not_listed_twice() {
        let mut screen = SensorSetupScreen::new();
        screen.add_discovered_sensor(found("a"));
        screen.update_connection_state("a", ConnectionState::Connected);
        screen.add_discovered_sensor(found("a"));
        assert!(screen.discovered_sensors.is_empty());
    }

    #[test]
    fn a_name_that_arrives_later_replaces_the_placeholder() {
        let mut screen = SensorSetupScreen::new();
        let mut unnamed = found("a");
        unnamed.name = "Unnamed Trainer".to_string();
        screen.add_discovered_sensor(unnamed);
        screen.add_discovered_sensor(found("a"));
        assert_eq!(screen.discovered_sensors.len(), 1);
        assert_eq!(screen.discovered_sensors[0].name, "KICKR");
    }

    #[test]
    fn a_new_scan_forgets_the_last_one() {
        let mut screen = SensorSetupScreen::new();
        screen.add_discovered_sensor(found("a"));
        screen.set_devices_seen(12);
        screen.set_scanning(false);

        screen.begin_scan();
        assert!(screen.is_scanning);
        assert!(screen.discovered_sensors.is_empty());
        assert_eq!(screen.devices_seen, 0);
    }

    #[test]
    fn hint_says_whether_bluetooth_saw_anything() {
        assert_eq!(empty_scan_hint(true, 0, false), "Searching…");
        assert!(empty_scan_hint(false, 0, false).contains("No Bluetooth devices were seen"));
        assert!(empty_scan_hint(false, 5, false).contains("Bluetooth works"));
    }

    #[test]
    fn hint_does_not_say_nothing_was_found_while_a_sensor_is_connected() {
        // The trainer is connected and the scan found nothing else: the screen must not
        // tell the rider no trainer was found.
        let hint = empty_scan_hint(false, 40, true);
        assert!(hint.contains("No other sensors"), "{hint}");
    }

    #[test]
    fn scan_button_and_lists_are_on_screen() {
        use crate::ui::render_check::{assert_shows, painted_text};

        let mut screen = SensorSetupScreen::new();
        screen.add_discovered_sensor(found("a"));
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Back");
        assert_shows(&texts, "Scan for sensors");
        assert_shows(&texts, "Connected");
        assert_shows(&texts, "Found");
        assert_shows(&texts, "Connect");

        screen.begin_scan();
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Stop scanning");
        assert_shows(&texts, "Bluetooth devices seen in this scan: 0");
    }
}
