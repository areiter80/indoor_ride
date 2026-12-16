//! Home screen implementation.
//!
//! Start a ride, workouts, sensors, history and settings, and an FTP suggestion from
//! intervals.icu when there is one.

use egui::{RichText, Ui, Vec2};

use super::Screen;

/// The FTP note at the top of Home.
#[derive(Debug, Clone, PartialEq)]
pub enum FtpBanner {
    /// intervals.icu's eFTP is enough above the rider's FTP to suggest it.
    Suggest { eftp_watts: u16, ftp_watts: u16 },
    /// What happened to the last suggestion (or why it couldn't be used).
    Message(String),
}

/// What the rider did on Home this frame.
#[derive(Debug, Clone, PartialEq)]
pub enum HomeAction {
    None,
    Go(Screen),
    /// Use this FTP (watts) from now on.
    UseFtp(u16),
    /// Don't suggest this eFTP (watts) again.
    NotNow(u16),
    /// Close the message.
    CloseMessage,
}

/// Home screen UI.
pub struct HomeScreen;

impl HomeScreen {
    /// Render the home screen.
    pub fn show(ui: &mut Ui, ftp: Option<&FtpBanner>) -> HomeAction {
        let mut next_screen = None;
        let mut action = HomeAction::None;

        ui.vertical_centered(|ui| {
            ui.add_space(40.0);

            // Title
            ui.label(RichText::new("Indoor Ride").size(48.0).strong());
            ui.add_space(8.0);
            ui.label(RichText::new("Indoor Cycling Training").size(18.0).weak());

            ui.add_space(24.0);
            if let Some(banner) = ftp {
                action = show_banner(ui, banner);
            }
            ui.add_space(36.0);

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

            ui.add_space(16.0);

            if ui
                .add_sized(
                    button_size,
                    egui::Button::new(RichText::new("Plan a week").size(20.0)),
                )
                .clicked()
            {
                next_screen = Some(Screen::Planner);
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

        match next_screen {
            Some(screen) => HomeAction::Go(screen),
            None => action,
        }
    }
}

fn show_banner(ui: &mut Ui, banner: &FtpBanner) -> HomeAction {
    let mut action = HomeAction::None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_max_width(520.0);
        match banner {
            FtpBanner::Suggest {
                eftp_watts,
                ftp_watts,
            } => {
                ui.label(
                    RichText::new(format!(
                        "intervals.icu estimates your FTP at {eftp_watts} W (yours: {ftp_watts} W)."
                    ))
                    .size(16.0),
                );
                ui.horizontal(|ui| {
                    if ui.button(format!("Use {eftp_watts} W")).clicked() {
                        action = HomeAction::UseFtp(*eftp_watts);
                    }
                    if ui.button("Not now").clicked() {
                        action = HomeAction::NotNow(*eftp_watts);
                    }
                });
            }
            FtpBanner::Message(text) => {
                ui.horizontal(|ui| {
                    ui.label(text);
                    if ui.button("OK").clicked() {
                        action = HomeAction::CloseMessage;
                    }
                });
            }
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::render_check::{assert_shows, painted_text};

    #[test]
    fn all_buttons_are_on_screen() {
        let texts = painted_text(|ui| {
            HomeScreen::show(ui, None);
        });
        for label in [
            "Start a ride",
            "Workouts",
            "Plan a week",
            "Sensors",
            "History",
            "Settings",
            "Uploads",
        ] {
            assert_shows(&texts, label);
        }
    }

    #[test]
    fn an_ftp_suggestion_offers_to_use_it() {
        let banner = FtpBanner::Suggest {
            eftp_watts: 258,
            ftp_watts: 250,
        };
        let texts = painted_text(|ui| {
            HomeScreen::show(ui, Some(&banner));
        });
        for label in [
            "intervals.icu estimates your FTP at 258 W (yours: 250 W).",
            "Use 258 W",
            "Not now",
            "Start a ride",
        ] {
            assert_shows(&texts, label);
        }
    }
}
