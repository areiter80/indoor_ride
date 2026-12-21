//! Home screen implementation.
//!
//! Start a ride, workouts, sensors, history and settings, an FTP suggestion from
//! intervals.icu when there is one, and today's planned ride while intervals.icu is on.

use egui::{Button, RichText, Ui, Vec2};

use super::workout_library::{Planned, PlannedState};
use super::Screen;
use crate::sync::intervals::PlannedWorkout;
use crate::ui::widgets::{error_text, heading_role, primary_button};
use crate::workouts::shorthand::duration_text;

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
    /// Get this planned ride and show it in Workouts, ready to ride.
    RidePlanned(PlannedWorkout),
    /// Ask intervals.icu for today's rides again.
    LookAgain,
}

/// Home screen UI.
pub struct HomeScreen;

impl HomeScreen {
    /// Render the home screen. `planned` is today on intervals.icu, `None` while
    /// intervals.icu is off.
    pub fn show(ui: &mut Ui, ftp: Option<&FtpBanner>, planned: Option<&Planned>) -> HomeAction {
        let mut next_screen = None;
        let mut action = HomeAction::None;

        ui.vertical_centered(|ui| {
            ui.add_space(40.0);

            heading_role(&ui.label(RichText::new("Indoor Ride").size(32.0).strong()));

            ui.add_space(16.0);
            if let Some(banner) = ftp {
                action = show_banner(ui, banner);
            }
            if let Some(planned) = planned {
                ui.add_space(16.0);
                if let Some(chosen) = show_planned(ui, planned) {
                    action = chosen;
                }
            }
            ui.add_space(36.0);

            // Main action buttons
            let button_size = Vec2::new(280.0, 60.0);

            if ui
                .add_sized(
                    button_size,
                    primary_button(ui, RichText::new("Start a ride").size(20.0)),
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

/// Today's planned rides, each with a button that gets it and opens it in Workouts.
fn show_planned(ui: &mut Ui, planned: &Planned) -> Option<HomeAction> {
    let mut action = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_max_width(520.0);
        ui.label(RichText::new("Today on intervals.icu").size(16.0).strong());
        match &planned.state {
            PlannedState::Loading => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Looking for today's ride…");
                });
            }
            PlannedState::Failed(why) => {
                ui.label(error_text(ui, format!("Couldn't look: {why}")));
            }
            PlannedState::Ready(rides) if rides.is_empty() => {
                ui.label("No ride planned today.");
            }
            PlannedState::Ready(rides) => {
                let label = if rides.len() == 1 {
                    "Ride today's workout"
                } else {
                    "Ride this one"
                };
                for ride in rides {
                    let name = match ride.seconds {
                        Some(seconds) => format!("{} ({})", ride.name, duration_text(seconds)),
                        None => ride.name.clone(),
                    };
                    ui.label(RichText::new(name).size(16.0));
                    if planned.getting == Some(ride.event_id) {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Getting it from intervals.icu…");
                        });
                    } else {
                        let free = planned.getting.is_none();
                        let button = ui
                            .add_enabled(
                                free,
                                primary_button(ui, RichText::new(label).size(18.0))
                                    .min_size(Vec2::new(240.0, 44.0)),
                            )
                            .on_disabled_hover_text("Another workout is being downloaded.");
                        if button.clicked() {
                            action = Some(HomeAction::RidePlanned(ride.clone()));
                        }
                    }
                }
            }
        }
        if let Some((text, true)) = &planned.message {
            ui.label(error_text(ui, text.clone()));
        }
        if !matches!(planned.state, PlannedState::Loading)
            && ui.add(Button::new("Look again")).clicked()
        {
            action = Some(HomeAction::LookAgain);
        }
    });
    action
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
            HomeScreen::show(ui, None, None);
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
            HomeScreen::show(ui, Some(&banner), None);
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

    fn ride(event_id: i64, name: &str) -> PlannedWorkout {
        PlannedWorkout {
            event_id,
            name: name.to_string(),
            sport: Some("Ride".to_string()),
            seconds: Some(3600),
        }
    }

    #[test]
    fn todays_planned_ride_has_a_ride_button() {
        let planned = Planned {
            state: PlannedState::Ready(vec![ride(1, "Sweet Spot 3x15")]),
            ..Planned::default()
        };
        let texts = painted_text(|ui| {
            HomeScreen::show(ui, None, Some(&planned));
        });
        for label in [
            "Today on intervals.icu",
            "Sweet Spot 3x15 (1h)",
            "Ride today's workout",
            "Look again",
            "Start a ride",
        ] {
            assert_shows(&texts, label);
        }
    }

    #[test]
    fn each_of_several_planned_rides_has_its_own_button() {
        let planned = Planned {
            state: PlannedState::Ready(vec![ride(1, "Openers"), ride(2, "Endurance")]),
            getting: Some(2),
            ..Planned::default()
        };
        let texts = painted_text(|ui| {
            HomeScreen::show(ui, None, Some(&planned));
        });
        for label in [
            "Openers (1h)",
            "Ride this one",
            "Endurance (1h)",
            "Getting it from intervals.icu…",
        ] {
            assert_shows(&texts, label);
        }
    }

    #[test]
    fn no_ride_or_a_failure_says_so() {
        let none = Planned {
            state: PlannedState::Ready(Vec::new()),
            ..Planned::default()
        };
        let texts = painted_text(|ui| {
            HomeScreen::show(ui, None, Some(&none));
        });
        assert_shows(&texts, "No ride planned today.");

        let failed = Planned {
            state: PlannedState::Failed("no connection".to_string()),
            message: Some(("Openers wasn't downloaded: timed out.".to_string(), true)),
            ..Planned::default()
        };
        let texts = painted_text(|ui| {
            HomeScreen::show(ui, None, Some(&failed));
        });
        assert_shows(&texts, "Couldn't look: no connection");
        assert_shows(&texts, "Openers wasn't downloaded: timed out.");
    }

    #[test]
    fn nothing_about_intervals_icu_shows_while_it_is_off() {
        let texts = painted_text(|ui| {
            HomeScreen::show(ui, None, None);
        });
        assert!(!texts.iter().any(|t| t.contains("intervals.icu")));
    }
}
