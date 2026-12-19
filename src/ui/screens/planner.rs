//! The weekly planner: a training-stress target and the minutes free each day give a
//! proposed week from the library. The rider can change any day, then sends the week to
//! their intervals.icu calendar. Nothing is sent until they press Send.

use chrono::NaiveDate;
use egui::{ComboBox, DragValue, RichText, ScrollArea, Ui};

use crate::metrics::planner::{plan_week, week_dates, Candidate, Day, Week};
use crate::sync::intervals::{CalendarWorkout, NewWorkoutEvent};
use crate::ui::format::format_duration_short;
use crate::ui::widgets::{accessible_name, heading};
use crate::workouts::course::write_mrc;
use crate::workouts::Workout;

/// The start of every `external_id` the planner sends.
pub const PLAN_ID_PREFIX: &str = "indoor-ride-plan-";

/// What the rider asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlannerAction {
    None,
    Back,
    /// Another week was chosen: look at its calendar.
    WeekChanged,
    /// Put the week on intervals.icu.
    Send,
}

/// A library workout the planner can use.
#[derive(Debug, Clone)]
pub struct PlanEntry {
    /// Path relative to `workouts/`.
    pub relative: String,
    pub candidate: Candidate,
    pub workout: Workout,
}

/// The week's intervals.icu calendar.
#[derive(Debug, Clone, PartialEq)]
pub enum Calendar {
    /// intervals.icu is off or has no key.
    Off(String),
    Loading,
    Ready(Vec<CalendarWorkout>),
    Failed(String),
}

/// The planner screen.
#[derive(Debug)]
pub struct PlannerScreen {
    pub today: NaiveDate,
    /// The Monday of the week being planned.
    pub monday: NaiveDate,
    pub weekly_tss: u16,
    pub day_minutes: [u16; 7],
    /// Intensity factor at which a workout counts as hard.
    pub hard_intensity: f64,
    /// The library workouts that can be planned (fixed lengths and power targets only).
    pub entries: Vec<PlanEntry>,
    /// Library workouts left out, and why, in a few words.
    pub left_out: usize,
    pub calendar: Calendar,
    /// Each day's pick, an index into `entries`.
    pub picks: [Option<usize>; 7],
    /// What happened, and whether it's an error.
    pub status: Option<(String, bool)>,
    /// The week is being sent.
    pub sending: bool,
}

impl PlannerScreen {
    pub fn new(
        today: NaiveDate,
        monday: NaiveDate,
        weekly_tss: u16,
        day_minutes: [u16; 7],
    ) -> Self {
        Self {
            today,
            monday,
            weekly_tss,
            day_minutes,
            hard_intensity: 0.85,
            entries: Vec::new(),
            left_out: 0,
            calendar: Calendar::Loading,
            picks: [None; 7],
            status: None,
            sending: false,
        }
    }

    /// The rides already on the calendar on `date`.
    pub fn planned_on(&self, date: NaiveDate) -> Vec<&CalendarWorkout> {
        match &self.calendar {
            Calendar::Ready(events) => events
                .iter()
                .filter(|e| e.date == date && e.is_ride())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The days as the planner sees them: past days and days with a ride already planned
    /// are taken.
    pub fn days(&self) -> Vec<Day> {
        week_dates(self.monday)
            .iter()
            .zip(self.day_minutes)
            .map(|(&date, minutes)| Day {
                date,
                minutes,
                taken: date < self.today || !self.planned_on(date).is_empty(),
            })
            .collect()
    }

    /// Propose a week from the library, replacing every pick.
    pub fn propose(&mut self) {
        let candidates: Vec<Candidate> = self.entries.iter().map(|e| e.candidate.clone()).collect();
        let Week { picks } = plan_week(
            &candidates,
            &self.days(),
            f64::from(self.weekly_tss),
            self.hard_intensity,
        );
        for (slot, pick) in self.picks.iter_mut().zip(picks) {
            *slot = pick;
        }
    }

    /// The planned stress and seconds.
    pub fn totals(&self) -> (f64, u32) {
        self.picks
            .iter()
            .flatten()
            .filter_map(|&i| self.entries.get(i))
            .fold((0.0, 0), |(tss, s), e| {
                (tss + e.candidate.tss, s + e.candidate.seconds)
            })
    }

    /// The picked days as calendar events, each with its workout as `.mrc` at `ftp_watts`.
    pub fn events(&self, ftp_watts: u16) -> Result<Vec<NewWorkoutEvent>, String> {
        let days = self.days();
        let mut events = Vec::new();
        for (day, pick) in days.iter().zip(self.picks) {
            let Some(entry) = pick.and_then(|i| self.entries.get(i)) else {
                continue;
            };
            if day.taken {
                continue;
            }
            let (mrc, _) = write_mrc(&entry.workout, ftp_watts)
                .map_err(|e| format!("{} can't be sent: {e}", entry.candidate.name))?;
            events.push(NewWorkoutEvent::ride(
                day.date,
                &entry.candidate.name,
                &format!("Planned by Indoor Ride from {}", entry.relative),
                format!("{PLAN_ID_PREFIX}{}", day.date.format("%Y-%m-%d")),
                entry.candidate.seconds,
                entry.candidate.tss.round() as u32,
                mrc,
            ));
        }
        Ok(events)
    }

    pub fn show(&mut self, ui: &mut Ui) -> PlannerAction {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.show_contents(ui))
            .inner
    }

    fn show_contents(&mut self, ui: &mut Ui) -> PlannerAction {
        let mut action = PlannerAction::None;
        ui.horizontal(|ui| {
            if ui.button("⬅ Back").clicked() {
                action = PlannerAction::Back;
            }
            heading(ui, "Plan a week");
        });
        ui.label(
            "Choose the week's training stress and the minutes you have each day. The planner \
             picks workouts from your library; change any day, then send the week to your \
             intervals.icu calendar.",
        );
        ui.add_space(8.0);

        let this_monday = crate::metrics::planner::monday_of(self.today);
        let next_monday = this_monday + chrono::Days::new(7);
        let mut inputs_changed = false;
        ui.horizontal(|ui| {
            ui.label("Week of");
            for monday in [this_monday, next_monday] {
                let chosen = self.monday == monday;
                // A mark, not only the fill, shows the chosen week.
                let mark = if chosen { "✔ " } else { "" };
                let label = format!("{mark}{}", monday.format("%a %-d %b"));
                if ui.selectable_label(chosen, label).clicked() && self.monday != monday {
                    self.monday = monday;
                    action = PlannerAction::WeekChanged;
                }
            }
            ui.add_space(16.0);
            let label = ui.label("Target TSS");
            inputs_changed |= ui
                .add(DragValue::new(&mut self.weekly_tss).range(10..=2000))
                .labelled_by(label.id)
                .changed();
        });
        match &self.calendar {
            Calendar::Off(why) => {
                ui.label(RichText::new(why).weak());
            }
            Calendar::Loading => {
                ui.label(RichText::new("Looking at your intervals.icu calendar…").weak());
            }
            Calendar::Failed(why) => {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("The calendar couldn't be read: {why}"),
                );
            }
            Calendar::Ready(_) => {}
        }
        if self.entries.is_empty() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "No library workouts can be planned: the planner uses workouts with fixed \
                 lengths and power targets.",
            );
        } else if self.left_out > 0 {
            ui.label(
                RichText::new(if self.left_out == 1 {
                    "1 library workout with lap or free-ride steps isn't planned.".to_string()
                } else {
                    format!(
                        "{} library workouts with lap or free-ride steps aren't planned.",
                        self.left_out
                    )
                })
                .weak(),
            );
        }
        ui.add_space(8.0);

        let days = self.days();
        let entries = &self.entries;
        egui::Grid::new("planner_week")
            .num_columns(5)
            .spacing([16.0, 8.0])
            .striped(true)
            .show(ui, |ui| {
                ui.label(RichText::new("Day").strong());
                ui.label(RichText::new("Minutes").strong());
                ui.label(RichText::new("Workout").strong());
                ui.label(RichText::new("Time").strong());
                ui.label(RichText::new("TSS").strong());
                ui.end_row();
                for (index, day) in days.iter().enumerate() {
                    ui.label(day.date.format("%a %-d %b").to_string());
                    let past = day.date < self.today;
                    if past {
                        ui.label("");
                    } else {
                        let minutes = ui.add(
                            DragValue::new(&mut self.day_minutes[index])
                                .range(0..=480)
                                .speed(5),
                        );
                        let name = format!("Minutes on {}", day.date.format("%A %-d %B"));
                        inputs_changed |= accessible_name(minutes, name).changed();
                    }
                    let already: Vec<String> = match &self.calendar {
                        Calendar::Ready(events) => events
                            .iter()
                            .filter(|e| e.date == day.date && e.is_ride())
                            .map(|e| e.name.clone())
                            .collect(),
                        _ => Vec::new(),
                    };
                    if past {
                        ui.label(RichText::new("past").weak());
                        ui.label("");
                        ui.label("");
                    } else if !already.is_empty() {
                        ui.label(
                            RichText::new(format!("Already planned: {}", already.join(", ")))
                                .weak(),
                        );
                        ui.label("");
                        ui.label("");
                    } else {
                        let limit = u32::from(day.minutes) * 60;
                        let pick = &mut self.picks[index];
                        let chosen = pick
                            .and_then(|i| entries.get(i))
                            .map_or("Rest".to_string(), |e| e.candidate.name.clone());
                        ComboBox::from_id_salt(("planner_pick", index))
                            .width(240.0)
                            .selected_text(chosen)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(pick, None, "Rest");
                                for (i, entry) in entries.iter().enumerate() {
                                    if entry.candidate.seconds <= limit {
                                        let label = format!(
                                            "{} ({}, TSS {:.0})",
                                            entry.candidate.name,
                                            format_duration_short(entry.candidate.seconds),
                                            entry.candidate.tss
                                        );
                                        ui.selectable_value(pick, Some(i), label);
                                    }
                                }
                            });
                        match pick.and_then(|i| entries.get(i)) {
                            Some(entry) => {
                                ui.label(format_duration_short(entry.candidate.seconds));
                                ui.label(format!("{:.0}", entry.candidate.tss));
                            }
                            None => {
                                ui.label("");
                                ui.label("");
                            }
                        }
                    }
                    ui.end_row();
                }
            });

        if inputs_changed {
            self.propose();
        }

        ui.add_space(8.0);
        let (tss, seconds) = self.totals();
        ui.label(
            RichText::new(format!(
                "Planned: TSS {tss:.0} of {} in {}.",
                self.weekly_tss,
                format_duration_short(seconds)
            ))
            .strong(),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Plan again").clicked() {
                self.propose();
            }
            let can_send = matches!(self.calendar, Calendar::Ready(_))
                && !self.sending
                && self.picks.iter().any(Option::is_some);
            if ui
                .add_enabled(can_send, egui::Button::new("Send to intervals.icu"))
                .on_disabled_hover_text(if self.sending {
                    "Sending now."
                } else if !matches!(self.calendar, Calendar::Ready(_)) {
                    "The intervals.icu calendar hasn't loaded."
                } else {
                    "Pick at least one workout first."
                })
                .clicked()
            {
                action = PlannerAction::Send;
            }
            if self.sending {
                ui.spinner();
            }
        });
        if let Some((text, error)) = &self.status {
            let colour = if *error {
                ui.visuals().error_fg_color
            } else {
                ui.visuals().text_color()
            };
            ui.colored_label(colour, text);
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::render_check::{assert_shows, painted_text};
    use crate::workouts::shorthand::read_shorthand;

    fn entry(name: &str, text: &str, tss: f64, intensity: f64) -> PlanEntry {
        let workout = read_shorthand(text, name).unwrap();
        PlanEntry {
            relative: format!("{name}.txt"),
            candidate: Candidate {
                name: name.to_string(),
                seconds: workout.seconds(),
                tss,
                intensity_factor: intensity,
            },
            workout,
        }
    }

    fn screen() -> PlannerScreen {
        // Wednesday 16 December; the week of Monday 14.
        let today = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let monday = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let mut screen = PlannerScreen::new(today, monday, 200, [60, 60, 60, 60, 0, 60, 60]);
        screen.entries = vec![
            entry("Endurance", "Ride\n- 60m 65%", 42.0, 0.65),
            entry(
                "Sweet spot",
                "Warmup\n- 10m 55%\n\nMain Set 3x\n- 10m 90%\n- 5m 55%\n\nCooldown\n- 5m 50%",
                64.0,
                0.82,
            ),
            entry("Tempo", "Ride\n- 60m 78%", 61.0, 0.78),
        ];
        screen
    }

    #[test]
    fn past_days_and_planned_days_get_nothing_new() {
        let mut screen = screen();
        screen.calendar = Calendar::Ready(vec![CalendarWorkout {
            date: NaiveDate::from_ymd_opt(2026, 12, 19).unwrap(),
            name: "FasCat group ride".to_string(),
            sport: Some("Ride".to_string()),
            external_id: None,
        }]);
        screen.propose();

        assert_eq!(screen.picks[0], None);
        assert_eq!(screen.picks[1], None);
        assert_eq!(screen.picks[4], None);
        assert_eq!(screen.picks[5], None);
        assert!(
            screen.picks[2].is_some() && screen.picks[3].is_some() && screen.picks[6].is_some()
        );

        let events = screen.events(250).unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].start_date_local, "2026-12-16T00:00:00");
        assert_eq!(events[0].external_id, "indoor-ride-plan-2026-12-16");
        assert_eq!(events[0].sport, "VirtualRide");
        assert!(events[0].file_contents.contains("[COURSE HEADER]"));
        assert!(events[0].description.ends_with(".txt"));

        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for label in [
            "Plan a week",
            "Already planned: FasCat group ride",
            "past",
            "Send to intervals.icu",
        ] {
            assert_shows(&texts, label);
        }
    }

    #[test]
    fn a_rest_day_chosen_by_the_rider_is_not_sent() {
        let mut screen = screen();
        screen.calendar = Calendar::Ready(Vec::new());
        screen.propose();
        let before = screen.events(250).unwrap().len();
        screen.picks[2] = None;
        assert_eq!(screen.events(250).unwrap().len(), before - 1);
    }
}
