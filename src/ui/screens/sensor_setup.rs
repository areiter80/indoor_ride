//! Sensor setup screen: scan for Bluetooth sensors, connect and disconnect them.
//!
//! The screen only renders state and returns what the user asked for; the app does the
//! Bluetooth work and reports back through `add_discovered_sensor`,
//! `update_connection_state` and `set_scanning`.

use egui::{Align, Color32, Layout, RichText, Ui};

use crate::sensors::types::{ConnectionState, DiscoveredSensor, SensorState};

use super::Screen;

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
}

impl SensorSetupScreen {
    /// Create an empty screen.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a sensor found by the scan, ignoring duplicates and connected sensors.
    pub fn add_discovered_sensor(&mut self, sensor: DiscoveredSensor) {
        let known = self
            .discovered_sensors
            .iter()
            .any(|s| s.device_id == sensor.device_id)
            || self
                .connected_sensors
                .iter()
                .any(|s| s.device_id == sensor.device_id);
        if !known {
            self.discovered_sensors.push(sensor);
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

    /// Render the screen.
    pub fn show(&mut self, ui: &mut Ui) -> SensorSetupAction {
        let mut action = SensorSetupAction::None;

        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            if ui.button("← Back").clicked() {
                action = SensorSetupAction::Navigate(Screen::Home);
            }
            ui.heading("Sensors");
        });
        ui.add_space(8.0);
        ui.label(
            "Close the Wahoo app, Zwift and any other app that might connect to the KICKR \
             before connecting here: only one app can control the trainer.",
        );
        ui.add_space(12.0);

        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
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
                let (text, color) = state_label(sensor.connection_state);
                ui.label(RichText::new(text).color(color));
                ui.label(format!("{} — {}", sensor.name, sensor.sensor_type));
                if ui.button("Disconnect").clicked() {
                    action = SensorSetupAction::Disconnect(sensor.device_id.clone());
                }
            });
        }

        ui.add_space(16.0);
        ui.label(RichText::new("Found").strong());
        if self.discovered_sensors.is_empty() {
            ui.label(if self.is_scanning {
                "Searching…"
            } else {
                "Nothing found. Wake the sensors (pedal, wear the strap) and scan."
            });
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

        action
    }
}

/// Short label and colour for a connection state.
fn state_label(state: ConnectionState) -> (&'static str, Color32) {
    match state {
        ConnectionState::Connected => ("●", Color32::from_rgb(52, 168, 83)),
        ConnectionState::Connecting => ("◌", Color32::from_rgb(251, 188, 4)),
        ConnectionState::Reconnecting => ("◌", Color32::from_rgb(251, 188, 4)),
        ConnectionState::Disconnected => ("○", Color32::GRAY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::types::{Protocol, SensorType};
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
    fn a_connected_sensor_found_again_is_not_listed_twice() {
        let mut screen = SensorSetupScreen::new();
        screen.add_discovered_sensor(found("a"));
        screen.update_connection_state("a", ConnectionState::Connected);
        screen.add_discovered_sensor(found("a"));
        assert!(screen.discovered_sensors.is_empty());
    }
}
