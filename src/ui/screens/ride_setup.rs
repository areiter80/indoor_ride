//! Choosing what to ride: a fixed power in ERG, a ride in virtual gears, a ride that
//! holds a heart rate or a free ride here, or a workout from the library. The app fills
//! in whether a trainer is connected.

use egui::{DragValue, RichText, Ui};

use crate::ride::heart_rate::TARGET_BPM;
use crate::ride::plan::RideChoice;

use super::Screen;
use crate::ui::widgets::{accessible_name, error_text, heading};

/// Why the trainer-controlled ride buttons are greyed out.
const NO_TRAINER: &str = "Connect the trainer first (Sensors).";

/// What the rider asked for this frame.
#[derive(Debug, Clone)]
pub enum RideSetupAction {
    None,
    Start(RideChoice),
    Navigate(Screen),
}

/// Ride setup screen state.
#[derive(Debug)]
pub struct RideSetupScreen {
    pub trainer_connected: bool,
    /// The fixed-power ride's watts.
    pub fixed_watts: u16,
    /// The highest fixed power the form allows (the steady max from settings).
    pub max_watts: u16,
    /// The heart-rate ride's target; the app sets it from the settings each visit.
    pub heart_rate_bpm: u8,
    /// Why the last start failed.
    pub error: Option<String>,
}

impl Default for RideSetupScreen {
    fn default() -> Self {
        Self {
            trainer_connected: false,
            fixed_watts: 120,
            max_watts: 800,
            heart_rate_bpm: 130,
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
            heading(ui, "Start a ride");
        });
        // Scrolls, so the last choices stay reachable in a short window.
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.choices(ui, &mut action));
        action
    }

    /// Everything under the title: the warnings and the kinds of ride.
    fn choices(&mut self, ui: &mut Ui, action: &mut RideSetupAction) {
        ui.add_space(8.0);
        ui.label(
            "Only one app can control the KICKR: close the Wahoo app and Zwift, and turn off \
             BikeControl's trainer connection, before riding in ERG.",
        );
        if !self.trainer_connected {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(error_text(
                    ui,
                    "No trainer is connected, so only a free ride is possible.",
                ));
                if ui.button("Sensors").clicked() {
                    *action = RideSetupAction::Navigate(Screen::SensorSetup);
                }
            });
        }
        if let Some(error) = &self.error {
            ui.add_space(8.0);
            ui.label(error_text(ui, error));
        }

        ui.add_space(16.0);
        ui.label(RichText::new("Fixed power").strong());
        ui.horizontal(|ui| {
            accessible_name(
                ui.add(
                    DragValue::new(&mut self.fixed_watts)
                        .range(50..=self.max_watts)
                        .suffix(" W"),
                ),
                "Fixed power in watts",
            );
            let ride = ui
                .add_enabled(self.trainer_connected, egui::Button::new("Ride in ERG"))
                .on_disabled_hover_text(NO_TRAINER);
            if ride.clicked() {
                *action = RideSetupAction::Start(RideChoice::FixedPower(self.fixed_watts));
            }
        });

        ui.add_space(16.0);
        ui.label(RichText::new("Gears").strong());
        ui.label("Shift and set the grade from the keyboard; your cadence and gear set the power.");
        let gears = ui
            .add_enabled(self.trainer_connected, egui::Button::new("Ride in gears"))
            .on_disabled_hover_text(NO_TRAINER);
        if gears.clicked() {
            *action = RideSetupAction::Start(RideChoice::Gears);
        }

        ui.add_space(16.0);
        ui.label(RichText::new("Heart rate").strong());
        ui.label("ERG power moves slowly to hold your heart rate. It needs a heart-rate strap.");
        ui.horizontal(|ui| {
            accessible_name(
                ui.add(
                    DragValue::new(&mut self.heart_rate_bpm)
                        .range(TARGET_BPM)
                        .suffix(" bpm"),
                ),
                "Target heart rate",
            );
            let ride = ui
                .add_enabled(
                    self.trainer_connected,
                    egui::Button::new("Ride to heart rate"),
                )
                .on_disabled_hover_text(NO_TRAINER);
            if ride.clicked() {
                *action = RideSetupAction::Start(RideChoice::HeartRate(self.heart_rate_bpm));
            }
        });

        ui.add_space(16.0);
        ui.label(RichText::new("Workout").strong());
        if ui.button("Choose a workout…").clicked() {
            *action = RideSetupAction::Navigate(Screen::WorkoutLibrary);
        }

        ui.add_space(16.0);
        if ui.button("Free ride (no ERG)").clicked() {
            *action = RideSetupAction::Start(RideChoice::Free);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::render_check::{assert_shows, painted_text};

    #[test]
    fn every_kind_of_ride_is_offered() {
        let mut screen = RideSetupScreen {
            trainer_connected: true,
            ..RideSetupScreen::default()
        };
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for needle in [
            "Ride in ERG",
            "Ride in gears",
            "Ride to heart rate",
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
