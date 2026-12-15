//! The ride screen: shows what the ride controller reports and returns what the rider
//! asked for. This is the Phase 1 screen; Phase 4 makes it the TV-readable one.

use egui::{Color32, RichText, Ui};

use crate::ride::{RidePhase, RideView, TrainerHold, WorkoutProgress};
use crate::ui::widgets::{MetricDisplay, MetricSize};

/// What the rider asked for this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RideAction {
    None,
    Pause,
    Resume,
    SkipStep,
    End,
    DismissMessages,
    /// Leave the screen after the ride ended.
    Done,
}

/// What became of the ride file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveStatus {
    /// The ride hasn't ended yet.
    NotYet,
    Saved(String),
    /// The ride ended before a second was recorded.
    NothingRecorded,
    Failed(String),
}

const ERROR_RED: Color32 = Color32::from_rgb(234, 67, 53);
const WARNING_AMBER: Color32 = Color32::from_rgb(251, 188, 4);

/// Ride screen state.
#[derive(Debug, Default)]
pub struct RideScreen {
    /// Asking "End the ride?"
    confirm_end: bool,
}

impl RideScreen {
    pub fn new() -> Self {
        Self::default()
    }

    /// Render the screen.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        title: &str,
        view: &RideView,
        save: &SaveStatus,
    ) -> RideAction {
        let mut action = RideAction::None;

        if ui.input(|i| i.key_pressed(egui::Key::Space)) {
            action = match view.phase {
                RidePhase::Riding => RideAction::Pause,
                RidePhase::Paused => RideAction::Resume,
                _ => RideAction::None,
            };
        }

        ui.horizontal(|ui| {
            ui.heading(title);
            ui.add_space(16.0);
            if let Some((text, color)) = phase_banner(view.phase) {
                ui.label(RichText::new(text).size(20.0).strong().color(color));
            }
        });
        ui.label(erg_line(view));
        ui.add_space(12.0);

        ui.horizontal_wrapped(|ui| {
            MetricDisplay::power(view.current.power_watts)
                .with_size(MetricSize::Large)
                .show(ui);
            let target = match view.hold {
                Some(TrainerHold::Power(watts)) => watts.to_string(),
                _ => "--".to_string(),
            };
            MetricDisplay::new(target, "W", "Target")
                .with_size(MetricSize::Large)
                .show(ui);
            MetricDisplay::cadence(view.current.cadence_rpm)
                .with_size(MetricSize::Large)
                .show(ui);
            MetricDisplay::heart_rate(view.current.heart_rate_bpm)
                .with_size(MetricSize::Large)
                .show(ui);
            MetricDisplay::duration(view.elapsed_seconds)
                .with_size(MetricSize::Large)
                .show(ui);
        });

        if let Some(workout) = &view.workout {
            ui.add_space(8.0);
            ui.label(RichText::new(workout_line(workout)).size(18.0));
            if workout.free_ride && !workout.complete {
                ui.label(
                    RichText::new(
                        "Free ride: the trainer holds the easy low target until resistance \
                         mode is added.",
                    )
                    .size(16.0),
                );
            }
            for cue in &workout.cues {
                ui.label(RichText::new(cue).size(18.0).strong());
            }
        }

        if !view.messages.is_empty() {
            ui.add_space(12.0);
            for message in &view.messages {
                let text = RichText::new(&message.text).size(16.0);
                ui.label(if message.is_error {
                    text.color(ERROR_RED)
                } else {
                    text
                });
            }
            if ui.button("Dismiss messages").clicked() {
                action = RideAction::DismissMessages;
            }
        }

        ui.add_space(16.0);
        if view.phase == RidePhase::Ended {
            ui.label(RichText::new(save_line(save)).size(16.0));
            if ui.button("Back to Home").clicked() {
                action = RideAction::Done;
            }
        } else if self.confirm_end {
            ui.horizontal(|ui| {
                ui.label(RichText::new("End the ride and save it?").size(18.0));
                if ui.button("End ride").clicked() {
                    self.confirm_end = false;
                    action = RideAction::End;
                }
                if ui.button("Keep riding").clicked() {
                    self.confirm_end = false;
                }
            });
        } else {
            ui.horizontal(|ui| {
                match view.phase {
                    RidePhase::Riding if ui.button("Pause (Space)").clicked() => {
                        action = RideAction::Pause;
                    }
                    RidePhase::Paused if ui.button("Resume (Space)").clicked() => {
                        action = RideAction::Resume;
                    }
                    _ => {}
                }
                let can_skip = view.workout.as_ref().is_some_and(|w| {
                    !w.complete && (w.steps > 1 || w.step_remaining_seconds.is_none())
                }) && matches!(view.phase, RidePhase::Riding | RidePhase::Paused);
                if can_skip && ui.button("Skip step").clicked() {
                    action = RideAction::SkipStep;
                }
                if ui.button("End ride").clicked() {
                    self.confirm_end = true;
                }
            });
        }

        action
    }
}

fn phase_banner(phase: RidePhase) -> Option<(&'static str, Color32)> {
    match phase {
        RidePhase::Ready | RidePhase::Riding => None,
        RidePhase::Paused => Some(("PAUSED", WARNING_AMBER)),
        RidePhase::LinkLost => Some(("TRAINER CONNECTION LOST: the clock is stopped", ERROR_RED)),
        RidePhase::Ended => Some(("ENDED", WARNING_AMBER)),
    }
}

fn erg_line(view: &RideView) -> String {
    if !view.controls_trainer {
        return "Free ride: the trainer isn't controlled.".to_string();
    }
    match (view.ramping, view.hold) {
        (true, Some(TrainerHold::Power(watts))) => format!("ERG: ramping back up, now {watts} W"),
        (false, Some(TrainerHold::Power(watts))) => format!("ERG: holding {watts} W"),
        (_, Some(TrainerHold::Resistance(percent))) => format!("Resistance: {percent}%"),
        (_, None) => "ERG: no target in force".to_string(),
    }
}

fn save_line(save: &SaveStatus) -> String {
    match save {
        SaveStatus::NotYet => "Saving the ride…".to_string(),
        SaveStatus::Saved(path) => format!("Saved to {path}"),
        SaveStatus::NothingRecorded => "Nothing was recorded, so there is no ride file.".into(),
        SaveStatus::Failed(error) => format!("The ride could not be saved: {error}"),
    }
}

/// Where the rider is in the workout, in words.
fn workout_line(workout: &WorkoutProgress) -> String {
    if workout.complete {
        return "Workout complete".to_string();
    }
    let step = format!("Step {} of {}", workout.step, workout.steps);
    match workout.step_remaining_seconds {
        Some(left) => format!(
            "{step}: {} left in this step, {} left in the workout",
            clock(left),
            clock(workout.remaining_seconds),
        ),
        None => format!(
            "{step}: open-ended, {} so far; press Skip step to move on. {} left after it",
            clock(workout.step_elapsed_seconds),
            clock(workout.remaining_seconds),
        ),
    }
}

/// `m:ss`, or `h:mm:ss` from an hour.
fn clock(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ride::{Measurement, RideMessage};
    use crate::ui::render_check::{assert_shows, painted_text};

    fn view(phase: RidePhase) -> RideView {
        RideView {
            phase,
            elapsed_seconds: 754,
            distance_meters: 5000.0,
            controls_trainer: true,
            hold: Some(TrainerHold::Power(200)),
            resistance_mode: false,
            resistance_percent: 20,
            spiral: false,
            intensity_percent: 100,
            ramping: false,
            workout: Some(WorkoutProgress {
                name: "Sweet spot".into(),
                step: 2,
                steps: 4,
                step_elapsed_seconds: 60,
                step_remaining_seconds: Some(125),
                step_target_watts: Some(200),
                free_ride: false,
                cues: vec!["Stay seated".into()],
                remaining_seconds: 3600,
                complete: false,
            }),
            current: Measurement {
                power_watts: Some(198),
                cadence_rpm: Some(91),
                heart_rate_bpm: Some(142),
                speed_kmh: Some(32.0),
            },
            messages: vec![RideMessage {
                text: "The trainer didn't take the 200 W target: timeout".into(),
                is_error: true,
            }],
        }
    }

    #[test]
    fn a_ride_shows_its_numbers_step_messages_and_controls() {
        let mut screen = RideScreen::new();
        let view = view(RidePhase::Riding);
        let texts = painted_text(|ui| {
            screen.show(ui, "Sweet spot", &view, &SaveStatus::NotYet);
        });
        for needle in [
            "Sweet spot",
            "198",
            "Target",
            "91",
            "142",
            "12:34",
            "ERG: holding 200 W",
            "Step 2 of 4: 2:05 left in this step, 1:00:00 left in the workout",
            "Stay seated",
            "didn't take the 200 W target",
            "Pause (Space)",
            "Skip step",
            "End ride",
        ] {
            assert_shows(&texts, needle);
        }
    }

    #[test]
    fn a_lost_link_and_an_ended_ride_say_so() {
        let mut screen = RideScreen::new();
        let lost = view(RidePhase::LinkLost);
        let texts = painted_text(|ui| {
            screen.show(ui, "Sweet spot", &lost, &SaveStatus::NotYet);
        });
        assert_shows(&texts, "TRAINER CONNECTION LOST");

        let ended = view(RidePhase::Ended);
        let saved = SaveStatus::Saved("/rides/2026-12-14 1800 Sweet spot.fit".into());
        let texts = painted_text(|ui| {
            screen.show(ui, "Sweet spot", &ended, &saved);
        });
        assert_shows(&texts, "Saved to /rides/2026-12-14 1800 Sweet spot.fit");
        assert_shows(&texts, "Back to Home");
    }

    #[test]
    fn a_free_ride_says_the_trainer_is_not_controlled() {
        let mut screen = RideScreen::new();
        let mut free = view(RidePhase::Riding);
        free.controls_trainer = false;
        free.workout = None;
        let texts = painted_text(|ui| {
            screen.show(ui, "Free ride", &free, &SaveStatus::NotYet);
        });
        assert_shows(&texts, "Free ride: the trainer isn't controlled.");
    }

    #[test]
    fn a_lap_step_and_a_free_ride_step_say_so() {
        let mut screen = RideScreen::new();
        let mut lap = view(RidePhase::Riding);
        if let Some(workout) = lap.workout.as_mut() {
            workout.step_remaining_seconds = None;
            workout.free_ride = true;
        }
        let texts = painted_text(|ui| {
            screen.show(ui, "Sweet spot", &lap, &SaveStatus::NotYet);
        });
        assert_shows(
            &texts,
            "Step 2 of 4: open-ended, 1:00 so far; press Skip step to move on. 1:00:00 left \
             after it",
        );
        assert_shows(&texts, "Free ride: the trainer holds the easy low target");
        assert_shows(&texts, "Skip step");
    }

    #[test]
    fn clock_formats_minutes_and_hours() {
        assert_eq!(clock(65), "1:05");
        assert_eq!(clock(3600), "1:00:00");
    }
}
