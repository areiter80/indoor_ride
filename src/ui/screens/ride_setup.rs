//! Choosing what to ride: a fixed power in ERG or a free ride here, or a workout from the
//! library. The app fills in whether a trainer is connected.

use egui::{Color32, DragValue, RichText, Ui};

use crate::ride::plan::RideChoice;

use super::Screen;

/// What the rider asked for this frame.
#[derive(Debug, Clone)]
pub enum RideSetupAction {
    None,
    Start(RideChoice),
    Navigate(Screen),
}

const ERROR_RED: Color32 = Color32::from_rgb(234, 67, 53);

/// Ride setup screen state.
#[derive(Debug)]
pub struct RideSetupScreen {
    pub trainer_connected: bool,
    /// The fixed-power ride's watts.
    pub fixed_watts: u16,
    /// The highest fixed power the form allows (the ceiling from settings).
    pub max_watts: u16,
    /// Why the last start failed.
    pub error: Option<String>,
}

impl Default for RideSetupScreen {
    fn default() -> Self {
        Self {
            trainer_connected: false,
            fixed_watts: 120,
            max_watts: 800,
            error: None,
        }
    }
}

impl RideSetupScreen {
    pub fn new() -> Self {
        Self::default()
    }

    /// Render the screen.
    pub fn show(&mut self, ui: &mut Ui) -> RideSetupAction {
        let mut action = RideSetupAction::None;

        ui.horizontal(|ui| {
            if ui.button("⬅ Back").clicked() {
                action = RideSetupAction::Navigate(Screen::Home);
            }
            ui.heading("Start a ride");
        });
        ui.add_space(8.0);
        ui.label(
            "Only one app can control the KICKR: close the Wahoo app and Zwift, and turn off \
             BikeControl's trainer connection, before riding in ERG.",
        );
        if !self.trainer_connected {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("No trainer is connected, so only a free ride is possible.")
                        .color(ERROR_RED),
                );
                if ui.button("Sensors").clicked() {
                    action = RideSetupAction::Navigate(Screen::SensorSetup);
                }
            });
        }
        if let Some(error) = &self.error {
            ui.add_space(8.0);
            ui.label(RichText::new(error).color(ERROR_RED));
        }

        ui.add_space(16.0);
        ui.label(RichText::new("Fixed power").strong());
        ui.horizontal(|ui| {
            ui.add(
                DragValue::new(&mut self.fixed_watts)
                    .range(50..=self.max_watts)
                    .suffix(" W"),
            );
            let ride = ui.add_enabled(self.trainer_connected, egui::Button::new("Ride in ERG"));
            if ride.clicked() {
                action = RideSetupAction::Start(RideChoice::FixedPower(self.fixed_watts));
            }
        });

        ui.add_space(16.0);
        ui.label(RichText::new("Workout").strong());
        if ui.button("Choose a workout…").clicked() {
            action = RideSetupAction::Navigate(Screen::WorkoutLibrary);
        }

        ui.add_space(16.0);
        if ui.button("Free ride (no ERG)").clicked() {
            action = RideSetupAction::Start(RideChoice::Free);
        }

        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::render_check::{assert_shows, painted_text};

    #[test]
    fn fixed_power_a_workout_and_a_free_ride_are_offered() {
        let mut screen = RideSetupScreen {
            trainer_connected: true,
            ..RideSetupScreen::default()
        };
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for needle in [
            "Ride in ERG",
            "Choose a workout",
            "Free ride (no ERG)",
            "Only one app can control the KICKR",
        ] {
            assert_shows(&texts, needle);
        }
    }

    #[test]
    fn without_a_trainer_it_says_only_a_free_ride_is_possible() {
        let mut screen = RideSetupScreen::default();
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "No trainer is connected");
    }
}
