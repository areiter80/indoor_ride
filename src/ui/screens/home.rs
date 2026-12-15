//! Home screen implementation.
//!
//! Start a ride, workouts, sensors, history and settings.

use egui::{RichText, Ui, Vec2};

use super::Screen;

/// Home screen UI.
pub struct HomeScreen;

impl HomeScreen {
    /// Render the home screen and return the next screen if navigation requested.
    pub fn show(ui: &mut Ui) -> Option<Screen> {
        let mut next_screen = None;

        ui.vertical_centered(|ui| {
            ui.add_space(40.0);

            // Title
            ui.label(RichText::new("Indoor Ride").size(48.0).strong());
            ui.add_space(8.0);
            ui.label(RichText::new("Indoor Cycling Training").size(18.0).weak());

            ui.add_space(60.0);

            // Main action buttons
            let button_size = Vec2::new(280.0, 60.0);

            if ui
                .add_sized(
                    button_size,
                    egui::Button::new(RichText::new("Start a ride").size(20.0)),
                )
                .clicked()
            {
                next_screen = Some(Screen::RideSetup);
            }

            ui.add_space(16.0);

            if ui
                .add_sized(
                    button_size,
                    egui::Button::new(RichText::new("Workouts").size(20.0)),
                )
                .clicked()
            {
                next_screen = Some(Screen::WorkoutLibrary);
            }

            ui.add_space(40.0);

            // Secondary buttons in a row
            ui.horizontal(|ui| {
                let small_button_size = Vec2::new(100.0, 44.0);

                ui.add_space((ui.available_width() - small_button_size.x * 4.0 - 48.0) / 2.0);

                if ui
                    .add_sized(
                        small_button_size,
                        egui::Button::new(RichText::new("Sensors").size(16.0)),
                    )
                    .clicked()
                {
                    next_screen = Some(Screen::SensorSetup);
                }

                ui.add_space(16.0);

                if ui
                    .add_sized(
                        small_button_size,
                        egui::Button::new(RichText::new("History").size(16.0)),
                    )
                    .clicked()
                {
                    next_screen = Some(Screen::RideHistory);
                }

                ui.add_space(16.0);

                if ui
                    .add_sized(
                        small_button_size,
                        egui::Button::new(RichText::new("Settings").size(16.0)),
                    )
                    .clicked()
                {
                    next_screen = Some(Screen::Settings);
                }

                ui.add_space(16.0);

                if ui
                    .add_sized(
                        small_button_size,
                        egui::Button::new(RichText::new("Uploads").size(16.0)),
                    )
                    .clicked()
                {
                    next_screen = Some(Screen::Uploads);
                }
            });
        });

        next_screen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::render_check::{assert_shows, painted_text};

    #[test]
    fn all_buttons_are_on_screen() {
        let texts = painted_text(|ui| {
            HomeScreen::show(ui);
        });
        for label in [
            "Start a ride",
            "Workouts",
            "Sensors",
            "History",
            "Settings",
            "Uploads",
        ] {
            assert_shows(&texts, label);
        }
    }
}
