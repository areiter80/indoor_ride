//! The workout library: the workouts in the data folder's `workouts/`, a preview of the
//! one chosen with any steps above the steady max flagged, importing files, and riding
//! the workout in ERG. The app fills in the library and runs imports.

use std::path::PathBuf;

use egui::{Color32, DragValue, RichText, ScrollArea, TextEdit, Ui};

use crate::storage::data_folder::WorkoutFile;
use crate::storage::workout_files::{ImportReport, LoadedWorkout};
use crate::workouts::limits::HighStep;
use crate::workouts::shorthand::{duration_text, step_text};
use crate::workouts::types::Workout;

use super::Screen;

/// What the rider asked for this frame.
#[derive(Debug, Clone)]
pub enum LibraryAction {
    None,
    /// Ride this workout in ERG.
    Ride(Workout),
    /// Save this workout as an `.mrc` file for other apps.
    ExportMrc(Workout),
    /// Choose files to import.
    ChooseFiles,
    /// Choose a folder to import.
    ChooseFolder,
    /// Files or folders dropped on the window.
    Import(Vec<PathBuf>),
    /// Import the files in `workouts/` that aren't imported yet.
    ImportNotImported,
    /// Import the report's files in watts as % of this FTP.
    ImportWithFtp(u16),
    CloseReport,
    /// Read `workouts/` again.
    Refresh,
    /// Open `workouts/` in Finder or Explorer.
    OpenFolder,
    Navigate(Screen),
}

/// Where the import is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ImportStatus {
    #[default]
    Idle,
    /// Files done, and how many (0 while folders are searched).
    Running(usize, usize),
    Done(ImportReport),
}

const ERROR_RED: Color32 = Color32::from_rgb(234, 67, 53);
const WARNING_AMBER: Color32 = Color32::from_rgb(251, 188, 4);

/// Workout library screen state.
#[derive(Debug)]
pub struct WorkoutLibraryScreen {
    pub workouts: Vec<LoadedWorkout>,
    /// Other workout files in `workouts/`, waiting to be imported.
    pub not_imported: Vec<WorkoutFile>,
    /// Where the workouts are, for the empty-library hint.
    pub workouts_folder: String,
    pub trainer_connected: bool,
    /// For the flags: the rider's steady max.
    pub steady_max_watts: u16,
    pub import: ImportStatus,
    /// The FTP files in watts were written for, as the rider chose it.
    pub ftp_for_watts: u16,
    /// Why the last action failed.
    pub error: Option<String>,
    /// What the last action did, e.g. where an export went.
    pub notice: Option<String>,
    /// The workout shown, by its path in `workouts/`.
    selected: Option<String>,
    filter: String,
}

impl Default for WorkoutLibraryScreen {
    fn default() -> Self {
        Self {
            workouts: Vec::new(),
            not_imported: Vec::new(),
            workouts_folder: String::new(),
            trainer_connected: false,
            steady_max_watts: 300,
            import: ImportStatus::Idle,
            ftp_for_watts: 200,
            error: None,
            notice: None,
            selected: None,
            filter: String::new(),
        }
    }
}

impl WorkoutLibraryScreen {
    pub fn new() -> Self {
        Self::default()
    }

    /// Render the screen.
    pub fn show(&mut self, ui: &mut Ui) -> LibraryAction {
        let mut action = LibraryAction::None;
        let importing = matches!(self.import, ImportStatus::Running(..));

        ui.horizontal(|ui| {
            if ui.button("⬅ Back").clicked() {
                action = LibraryAction::Navigate(Screen::Home);
            }
            ui.heading("Workouts");
            ui.add_space(16.0);
            ui.add_enabled_ui(!importing, |ui| {
                if ui.button("Import files…").clicked() {
                    action = LibraryAction::ChooseFiles;
                }
                if ui.button("Import folder…").clicked() {
                    action = LibraryAction::ChooseFolder;
                }
            });
            if ui.button("Open folder").clicked() {
                action = LibraryAction::OpenFolder;
            }
            if ui.button("Refresh").clicked() {
                action = LibraryAction::Refresh;
            }
        });
        ui.label(
            RichText::new(
                ".mrc, .erg, .fit and shorthand .txt files can also be dropped on this window.",
            )
            .weak(),
        );

        let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect()
        });
        if !dropped.is_empty() && !importing {
            action = LibraryAction::Import(dropped);
        }
        if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) {
            ui.label(
                RichText::new("Drop to import")
                    .strong()
                    .color(WARNING_AMBER),
            );
        }

        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(ERROR_RED));
        }
        if let Some(notice) = &self.notice {
            ui.label(notice);
        }
        if let Some(next) = self.import_status(ui) {
            action = next;
        }
        if !self.not_imported.is_empty() && !importing {
            ui.horizontal_wrapped(|ui| {
                let names: Vec<&str> = self
                    .not_imported
                    .iter()
                    .take(3)
                    .map(|f| f.relative.as_str())
                    .collect();
                let more = self.not_imported.len().saturating_sub(names.len());
                ui.label(format!(
                    "{} {} in the workouts folder {} not imported yet: {}{}.",
                    self.not_imported.len(),
                    plural(self.not_imported.len(), "file", "files"),
                    plural(self.not_imported.len(), "is", "are"),
                    names.join(", "),
                    if more > 0 {
                        format!(" and {more} more")
                    } else {
                        String::new()
                    }
                ));
                if ui.button("Import them").clicked() {
                    action = LibraryAction::ImportNotImported;
                }
            });
        }
        ui.separator();

        if self.workouts.is_empty() {
            ui.label(format!(
                "No workouts yet. Import .mrc, .erg or .fit files, or put shorthand .txt files \
                 in {} and press Refresh.",
                self.workouts_folder
            ));
            return action;
        }

        ui.columns(2, |columns| {
            if let Some(next) = self.list(&mut columns[0]) {
                action = next;
            }
            if let Some(next) = self.preview(&mut columns[1]) {
                action = next;
            }
        });
        action
    }

    /// The import's progress, or its report.
    fn import_status(&mut self, ui: &mut Ui) -> Option<LibraryAction> {
        let mut action = None;
        match &self.import {
            ImportStatus::Idle => {}
            ImportStatus::Running(done, total) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    if *total == 0 {
                        ui.label("Looking for workout files…");
                    } else {
                        ui.label(format!("Importing: {done} of {total} files"));
                    }
                });
            }
            ImportStatus::Done(report) => {
                ui.group(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(report_summary(report)).strong());
                        if ui.button("Close").clicked() {
                            action = Some(LibraryAction::CloseReport);
                        }
                    });
                    if !report.needs_ftp.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!(
                                "{} {} power in watts but no FTP. Which FTP {} written for?",
                                report.needs_ftp.len(),
                                plural(report.needs_ftp.len(), "file gives", "files give"),
                                plural(report.needs_ftp.len(), "was it", "were they"),
                            ));
                            ui.add(
                                DragValue::new(&mut self.ftp_for_watts)
                                    .range(50..=600)
                                    .suffix(" W"),
                            );
                            if ui.button("Import them").clicked() {
                                action = Some(LibraryAction::ImportWithFtp(self.ftp_for_watts));
                            }
                        });
                    }
                    ScrollArea::vertical()
                        .id_salt("import report")
                        .max_height(160.0)
                        .show(ui, |ui| {
                            for failure in &report.failed {
                                ui.label(
                                    RichText::new(format!("{}: {}", failure.file, failure.error))
                                        .color(ERROR_RED),
                                );
                            }
                            for file in &report.needs_ftp {
                                ui.label(format!("{}: needs an FTP", file.shown_as));
                            }
                            for imported in report.imported.iter().filter(|i| !i.notes.is_empty()) {
                                ui.label(
                                    RichText::new(format!(
                                        "{}: {}",
                                        imported.file,
                                        imported.notes.join(" ")
                                    ))
                                    .weak(),
                                );
                            }
                        });
                });
            }
        }
        action
    }

    /// The list of workouts, filtered by name.
    fn list(&mut self, ui: &mut Ui) -> Option<LibraryAction> {
        ui.add(
            TextEdit::singleline(&mut self.filter)
                .hint_text("Filter by name")
                .desired_width(f32::INFINITY),
        );
        let filter = self.filter.to_lowercase();
        let shown: Vec<&LoadedWorkout> = self
            .workouts
            .iter()
            .filter(|w| filter.is_empty() || w.relative.to_lowercase().contains(&filter))
            .collect();
        ui.label(
            RichText::new(format!(
                "{} of {} workouts",
                shown.len(),
                self.workouts.len()
            ))
            .weak(),
        );
        ScrollArea::vertical()
            .id_salt("workout list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for loaded in shown {
                    let label = match &loaded.workout {
                        Ok(workout) => {
                            let text = format!("{}  {}", workout.name, length_text(workout));
                            if loaded.high_steps.is_empty() {
                                RichText::new(text)
                            } else {
                                RichText::new(format!("{text}  (above steady max)"))
                                    .color(WARNING_AMBER)
                            }
                        }
                        Err(_) => RichText::new(format!("{}  (can't be used)", loaded.relative))
                            .color(ERROR_RED),
                    };
                    let selected = self.selected.as_deref() == Some(loaded.relative.as_str());
                    let response = ui.selectable_label(selected, label);
                    if response.clicked() {
                        self.selected = Some(loaded.relative.clone());
                    }
                    response.on_hover_text(&loaded.relative);
                }
            });
        None
    }

    /// The chosen workout: what it is, its steps, its flags, and Ride.
    fn preview(&self, ui: &mut Ui) -> Option<LibraryAction> {
        let Some(loaded) = self
            .selected
            .as_ref()
            .and_then(|s| self.workouts.iter().find(|w| &w.relative == s))
        else {
            ui.label("Choose a workout to see its steps.");
            return None;
        };
        let workout = match &loaded.workout {
            Ok(workout) => workout,
            Err(error) => {
                ui.label(RichText::new(&loaded.relative).strong());
                ui.label(RichText::new(format!("Can't be used: {error}")).color(ERROR_RED));
                ui.label(
                    "Fix the file in a text editor and press Refresh, or import the original \
                     again.",
                );
                return None;
            }
        };

        let mut action = None;
        ui.label(RichText::new(&workout.name).heading());
        ui.label(RichText::new(&loaded.relative).weak());
        ui.label(format!(
            "{}, {} {}",
            length_text(workout),
            workout.step_count(),
            plural(workout.step_count(), "step", "steps")
        ));
        for line in &workout.description {
            ui.label(line);
        }
        for high in &loaded.high_steps {
            ui.label(
                RichText::new(high_step_text(high, self.steady_max_watts)).color(WARNING_AMBER),
            );
        }
        for note in &loaded.notes {
            ui.label(RichText::new(note).weak());
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let ride = ui.add_enabled(self.trainer_connected, egui::Button::new("Ride in ERG"));
            if ride.clicked() {
                action = Some(LibraryAction::Ride(workout.clone()));
            }
            if ui.button("Export .mrc…").clicked() {
                action = Some(LibraryAction::ExportMrc(workout.clone()));
            }
            if !self.trainer_connected {
                ui.label(RichText::new("Connect the trainer first.").color(ERROR_RED));
                if ui.button("Sensors").clicked() {
                    action = Some(LibraryAction::Navigate(Screen::SensorSetup));
                }
            }
        });
        ui.label(
            RichText::new(
                "Only one app can control the KICKR: close the Wahoo app and Zwift, and turn \
                 off BikeControl's trainer connection, before riding in ERG.",
            )
            .weak(),
        );
        ui.add_space(8.0);
        ScrollArea::vertical()
            .id_salt("workout steps")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut number = 0;
                for block in &workout.blocks {
                    let header = match (&block.name, block.repeat) {
                        (Some(name), 1) => Some(name.clone()),
                        (Some(name), n) => Some(format!("{name} ({n} times)")),
                        (None, 1) => None,
                        (None, n) => Some(format!("{n} times")),
                    };
                    if let Some(header) = header {
                        ui.label(RichText::new(header).strong());
                    }
                    for step in &block.steps {
                        number += 1;
                        for cue in &step.cues {
                            ui.label(RichText::new(format!("      \u{201C}{cue}\u{201D}")).weak());
                        }
                        let text = format!("{number:>3}. {}", step_text(step));
                        if loaded.high_steps.iter().any(|h| h.step == number) {
                            ui.label(RichText::new(text).monospace().color(WARNING_AMBER));
                        } else {
                            ui.label(RichText::new(text).monospace());
                        }
                    }
                }
            });
        action
    }
}

/// How long a workout is: "1h 05m", plus "+ laps" if a step waits for Skip.
fn length_text(workout: &Workout) -> String {
    let seconds = workout.seconds();
    let time = if seconds == 0 {
        String::new()
    } else {
        duration_text(seconds)
    };
    match (time.is_empty(), workout.has_laps()) {
        (false, true) => format!("{time} + laps"),
        (true, true) => "laps only".to_string(),
        _ => time,
    }
}

fn high_step_text(high: &HighStep, steady_max_watts: u16) -> String {
    let how_long = match high.seconds_above {
        Some(seconds) => format!("for {}", duration_text(seconds)),
        None => "until Skip".to_string(),
    };
    let ceiling = if high.above_ceiling {
        "; the absolute ceiling caps it"
    } else {
        ""
    };
    format!(
        "Step {} goes to {} W, above the steady max of {steady_max_watts} W, {how_long}{ceiling}.",
        high.step, high.peak_watts
    )
}

fn report_summary(report: &ImportReport) -> String {
    let mut parts = vec![format!(
        "Imported {} {}",
        report.imported.len(),
        plural(report.imported.len(), "workout", "workouts")
    )];
    if !report.unchanged.is_empty() {
        parts.push(format!("{} already in the library", report.unchanged.len()));
    }
    if !report.failed.is_empty() {
        parts.push(format!("{} not imported", report.failed.len()));
    }
    if !report.needs_ftp.is_empty() {
        parts.push(format!("{} waiting for an FTP", report.needs_ftp.len()));
    }
    if report.ignored > 0 {
        parts.push(format!(
            "{} other {} skipped",
            report.ignored,
            plural(report.ignored, "file", "files")
        ));
    }
    format!("{}.", parts.join(", "))
}

fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 {
        one
    } else {
        many
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::workout_files::{ImportFailure, ImportFile, ImportedFile};
    use crate::ui::render_check::{assert_shows, painted_text};
    use crate::workouts::types::{Block, Power, Step, Target};

    fn loaded(relative: &str, workout: Result<Workout, String>) -> LoadedWorkout {
        LoadedWorkout {
            relative: relative.to_string(),
            workout,
            high_steps: Vec::new(),
            notes: Vec::new(),
        }
    }

    fn sprints() -> Workout {
        let mut step = Step::seconds(30, Target::Steady(Power::PercentFtp(200.0)));
        step.cues.push("All out".to_string());
        Workout::new(
            "Sprints",
            vec![
                Block::once(
                    Some("Warmup"),
                    vec![Step::seconds(600, Target::Steady(Power::PercentFtp(55.0)))],
                ),
                Block {
                    name: Some("Main".to_string()),
                    repeat: 4,
                    steps: vec![
                        step,
                        Step::seconds(270, Target::Steady(Power::PercentFtp(50.0))),
                    ],
                },
                Block::once(None, vec![Step::lap(Target::FreeRide)]),
            ],
        )
    }

    fn screen() -> WorkoutLibraryScreen {
        let mut sprints = loaded("tr/Sprints.txt", Ok(sprints()));
        sprints.high_steps.push(HighStep {
            step: 2,
            peak_watts: 400,
            seconds_above: Some(30),
            above_ceiling: false,
        });
        WorkoutLibraryScreen {
            workouts: vec![
                loaded("broken.txt", Err("line 2: can't read \"ten\"".into())),
                sprints,
            ],
            trainer_connected: true,
            ..WorkoutLibraryScreen::default()
        }
    }

    #[test]
    fn the_list_flags_high_and_broken_workouts_and_the_preview_shows_the_steps() {
        let mut screen = screen();
        screen.selected = Some("tr/Sprints.txt".to_string());
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for needle in [
            "broken.txt  (can't be used)",
            "Sprints  30m + laps  (above steady max)",
            "2 of 2 workouts",
            "30m + laps, 10 steps",
            "Step 2 goes to 400 W, above the steady max of 300 W, for 30s.",
            "Main (4 times)",
            "\u{201C}All out\u{201D}",
            "  2. 30s 200%",
            "  4. lap freeride",
            "Ride in ERG",
            "Export .mrc…",
            "Only one app can control the KICKR",
        ] {
            assert_shows(&texts, needle);
        }
    }

    #[test]
    fn a_broken_workout_says_why_and_cant_be_ridden() {
        let mut screen = screen();
        screen.selected = Some("broken.txt".to_string());
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Can't be used: line 2: can't read");
        assert!(!texts.iter().any(|t| t == "Ride in ERG"));
    }

    #[test]
    fn files_waiting_in_the_folder_and_an_empty_library_say_what_to_do() {
        let mut screen = WorkoutLibraryScreen {
            not_imported: ["a.mrc", "b.fit", "c.erg", "d.mrc"]
                .map(|name| WorkoutFile {
                    path: PathBuf::from(name),
                    relative: name.to_string(),
                })
                .to_vec(),
            workouts_folder: "/Users/me/Indoor Ride/workouts".to_string(),
            ..WorkoutLibraryScreen::default()
        };
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(
            &texts,
            "4 files in the workouts folder are not imported yet: a.mrc, b.fit, c.erg and 1 more.",
        );
        assert_shows(&texts, "Import them");
        assert_shows(
            &texts,
            "put shorthand .txt files in /Users/me/Indoor Ride/workouts",
        );
    }

    #[test]
    fn the_import_report_lists_failures_notes_and_asks_for_an_ftp() {
        let report = ImportReport {
            imported: vec![ImportedFile {
                file: "TR/a.mrc".into(),
                saved_as: "TR/a.txt".into(),
                notes: vec!["Left out 3 coaching texts.".into()],
            }],
            unchanged: vec!["TR/b.mrc".into()],
            failed: vec![ImportFailure {
                file: "TR/c.zwo".into(),
                error: "Zwift .zwo files aren't supported".into(),
            }],
            needs_ftp: vec![ImportFile::example("TR/watts.erg")],
            ignored: 2,
        };
        let mut screen = WorkoutLibraryScreen {
            import: ImportStatus::Done(report),
            ..screen()
        };
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for needle in [
            "Imported 1 workout, 1 already in the library, 1 not imported, 1 waiting for an \
             FTP, 2 other files skipped.",
            "TR/c.zwo: Zwift .zwo files aren't supported",
            "TR/a.mrc: Left out 3 coaching texts.",
            "1 file gives power in watts but no FTP. Which FTP was it written for?",
            "TR/watts.erg: needs an FTP",
        ] {
            assert_shows(&texts, needle);
        }

        screen.import = ImportStatus::Running(12, 40);
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Importing: 12 of 40 files");
    }
}
