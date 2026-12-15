//! Choosing what to ride: a workout from the data folder, a fixed power in ERG, or a free
//! ride. The app fills in the workouts and whether a trainer is connected.

use egui::{Color32, DragValue, RichText, ScrollArea, Ui};

use crate::ride::plan::RideChoice;
use crate::storage::workout_files::LoadedWorkout;

use super::Screen;

/// What the rider asked for this frame.
#[derive(Debug, Clone)]
pub enum RideSetupAction {
    None,
    Start(RideChoice),
    /// Read `workouts/` again.
    Refresh,
    /// Open `workouts/` in Finder or Explorer.
    OpenWorkoutsFolder,
    Navigate(Screen),
}

const ERROR_RED: Color32 = Color32::from_rgb(234, 67, 53);

/// Ride setup screen state.
#[derive(Debug)]
pub struct RideSetupScreen {
    pub workouts: Vec<LoadedWorkout>,
    /// Where the workouts are read from, for the empty-list hint.
    pub workouts_folder: String,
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
            workouts: Vec::new(),
            workouts_folder: String::new(),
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
        ui.horizontal(|ui| {
            ui.label(RichText::new("Workouts").strong());
            if ui.button("Refresh").clicked() {
                action = RideSetupAction::Refresh;
            }
            if ui.button("Open folder").clicked() {
                action = RideSetupAction::OpenWorkoutsFolder;
            }
        });
        if self.workouts.is_empty() {
            ui.label(format!(
                "No workouts yet. Put .mrc files in {} and press Refresh.",
                self.workouts_folder
            ));
        }
        ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            for loaded in &self.workouts {
                ui.horizontal(|ui| match &loaded.workout {
                    Ok(workout) => {
                        let ride =
                            ui.add_enabled(self.trainer_connected, egui::Button::new("Ride"));
                        if ride.clicked() {
                            action = RideSetupAction::Start(RideChoice::Workout(workout.clone()));
                        }
                        ui.label(RichText::new(&workout.name).strong());
                        ui.label(format!(
                            "{} min{}, {} steps",
                            workout.seconds().div_ceil(60),
                            if workout.has_laps() { " + laps" } else { "" },
                            workout.step_count()
                        ));
                        ui.label(RichText::new(&loaded.relative).weak());
                    }
                    Err(error) => {
                        ui.label(RichText::new(&loaded.relative).strong());
                        ui.label(RichText::new(format!("can't be used: {error}")).color(ERROR_RED));
                    }
                });
            }
        });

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
    use crate::workouts::types::{Power, Step, Target, Workout};

    fn workout() -> Workout {
        let step = Step::seconds(600, Target::Steady(Power::PercentFtp(90.0)));
        Workout::from_steps("Sweet spot", vec![step.clone(), step])
    }

    #[test]
    fn workouts_and_broken_files_are_listed() {
        let mut screen = RideSetupScreen {
            workouts: vec![
                LoadedWorkout {
                    relative: "sweet spot.mrc".into(),
                    workout: Ok(workout()),
                    high_steps: Vec::new(),
                    notes: Vec::new(),
                },
                LoadedWorkout {
                    relative: "broken.mrc".into(),
                    workout: Err("Missing required field: COURSE DATA".into()),
                    high_steps: Vec::new(),
                    notes: Vec::new(),
                },
            ],
            trainer_connected: true,
            ..RideSetupScreen::default()
        };
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for needle in [
            "Sweet spot",
            "20 min, 2 steps",
            "broken.mrc",
            "can't be used: Missing required field",
            "Ride in ERG",
            "Free ride (no ERG)",
            "Only one app can control the KICKR",
        ] {
            assert_shows(&texts, needle);
        }
    }

    #[test]
    fn without_a_trainer_it_says_only_a_free_ride_is_possible() {
        let mut screen = RideSetupScreen {
            workouts_folder: "/Users/me/Documents/Indoor Ride/workouts".into(),
            ..RideSetupScreen::default()
        };
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "No trainer is connected");
        assert_shows(
            &texts,
            "Put .mrc files in /Users/me/Documents/Indoor Ride/workouts",
        );
    }
}
