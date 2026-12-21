//! The workout library: the workouts in the data folder's `workouts/` as a table that
//! can be searched and sorted (duration, TSS, IF, NP and tag at the rider's FTP), a
//! preview of the one chosen with its time in zones and any steps above the steady max
//! flagged, importing files, and riding the workout in ERG. The app fills in the library
//! and runs imports.

use std::path::PathBuf;

use egui::{Align, Button, ComboBox, DragValue, RichText, ScrollArea, TextEdit, Ui};

use crate::metrics::workout_stats::{Tag, WorkoutStats, ZoneBounds, ZONE_NAMES};
use crate::storage::data_folder::WorkoutFile;
use crate::storage::settings::ZoneSettings;
use crate::storage::workout_files::{ImportReport, LoadedWorkout};
use crate::sync::intervals::PlannedWorkout;
use crate::ui::chart::workout_chart;
use crate::ui::widgets::{
    accessible_name, arrow_keys_in_list, error_text, heading, heading_role, primary_button,
    table_row, warning_text, Cell,
};
use crate::workouts::limits::HighStep;
use crate::workouts::search::{
    folders, parse_bound, search, shown_intensity_factor, shown_tss, Bounds, Column, Query, Row,
};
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
    /// Start a new workout in the builder.
    NewWorkout,
    /// Open this file (relative to `workouts/`) in the builder.
    Edit(String),
    /// Look on intervals.icu for today's planned rides again.
    RefreshPlanned,
    /// Download this planned workout into the library.
    GetPlanned(PlannedWorkout),
    Navigate(Screen),
}

/// Today's planned rides on intervals.icu, while intervals.icu is on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Planned {
    pub state: PlannedState,
    /// The planned workout being downloaded, by event id.
    pub getting: Option<i64>,
    /// What the last download did, and whether it failed.
    pub message: Option<(String, bool)>,
}

/// What intervals.icu said about today.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum PlannedState {
    #[default]
    Loading,
    Ready(Vec<PlannedWorkout>),
    Failed(String),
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

/// The table's columns after the name: what they sort by, their header and width. The
/// widths fit 15-point text ("1h20m", "Sweet Spot") with the buttons' padding.
const NUMBER_COLUMNS: [(Column, &str, f32); 5] = [
    (Column::Duration, "Time", 80.0),
    (Column::Tss, "TSS", 48.0),
    (Column::IntensityFactor, "IF", 52.0),
    (Column::NormalizedPower, "NP", 52.0),
    (Column::Tag, "Tag", 112.0),
];

/// The narrowest the name column gets; longer names are cut short with "…".
const NAME_MIN_WIDTH: f32 = 112.0;
/// The narrowest the preview beside the list gets.
const PREVIEW_MIN_WIDTH: f32 = 260.0;

/// How wide the list is in a screen `total` points wide: half, or as much as its table
/// needs when half is too narrow, as long as the preview keeps its minimum.
fn list_width(total: f32, spacing: f32) -> f32 {
    let half = (total - spacing) / 2.0;
    let table = NAME_MIN_WIDTH + NUMBER_COLUMNS.iter().map(|c| c.2 + spacing).sum::<f32>();
    half.max(table.min(total - spacing - PREVIEW_MIN_WIDTH))
}

/// The range filters as typed: minimum and maximum.
#[derive(Debug, Default)]
struct RangeText {
    minutes: [String; 2],
    tss: [String; 2],
    intensity_factor: [String; 2],
}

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
    /// The FTP and zones the numbers were worked out with.
    pub ftp_watts: u16,
    pub zones: ZoneBounds,
    pub import: ImportStatus,
    /// The FTP files in watts were written for, as the rider chose it.
    pub ftp_for_watts: u16,
    /// Why the last action failed.
    pub error: Option<String>,
    /// What the last action did, e.g. where an export went.
    pub notice: Option<String>,
    /// Today on intervals.icu; None while intervals.icu is off. Set by the app.
    pub planned: Option<Planned>,
    /// The workout shown, by its path in `workouts/`.
    selected: Option<String>,
    query: Query,
    ranges: RangeText,
}

impl Default for WorkoutLibraryScreen {
    fn default() -> Self {
        Self {
            workouts: Vec::new(),
            not_imported: Vec::new(),
            workouts_folder: String::new(),
            trainer_connected: false,
            steady_max_watts: 300,
            ftp_watts: 200,
            zones: ZoneSettings::default().bounds(),
            import: ImportStatus::Idle,
            ftp_for_watts: 200,
            error: None,
            notice: None,
            planned: None,
            selected: None,
            query: Query::default(),
            ranges: RangeText::default(),
        }
    }
}

impl WorkoutLibraryScreen {
    pub fn new() -> Self {
        Self::default()
    }

    /// Render the screen.
    /// Show the preview of `relative` (under `workouts/`).
    pub fn select(&mut self, relative: String) {
        self.selected = Some(relative);
    }

    /// The workout shown, by its path in `workouts/`.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn show(&mut self, ui: &mut Ui) -> LibraryAction {
        let mut action = LibraryAction::None;
        let importing = matches!(self.import, ImportStatus::Running(..));

        ui.horizontal(|ui| {
            if ui.button("⬅ Back").clicked() {
                action = LibraryAction::Navigate(Screen::Home);
            }
            heading(ui, "Workouts");
            ui.add_space(16.0);
            if ui.add(primary_button(ui, "New workout")).clicked() {
                action = LibraryAction::NewWorkout;
            }
            ui.separator();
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
                    .color(ui.visuals().warn_fg_color),
            );
        }

        if let Some(error) = &self.error {
            ui.label(error_text(ui, error));
        }
        if let Some(notice) = &self.notice {
            ui.label(notice);
        }
        if let Some(next) = self.import_status(ui) {
            action = next;
        }
        if let Some(next) = self.planned_today(ui, importing) {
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

        // The list and the preview side by side, like `ui.columns(2)`, except that the
        // list gets the width its table needs when half the window is too narrow.
        let spacing = ui.spacing().item_spacing.x;
        let total = ui.available_width();
        let left = list_width(total, spacing);
        let top_left = ui.cursor().min;
        let bottom = ui.max_rect().bottom();
        let pane = |ui: &mut Ui, x: f32, width: f32| {
            let rect =
                egui::Rect::from_min_max(egui::pos2(x, top_left.y), egui::pos2(x + width, bottom));
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::top_down_justified(egui::Align::LEFT)),
            );
            pane.set_width(width);
            pane
        };
        let mut list_ui = pane(ui, top_left.x, left);
        let mut preview_ui = pane(ui, top_left.x + left + spacing, total - left - spacing);
        if let Some(next) = self.list(&mut list_ui) {
            action = next;
        }
        if let Some(next) = self.preview(&mut preview_ui) {
            action = next;
        }
        let height = list_ui
            .min_rect()
            .height()
            .max(preview_ui.min_rect().height());
        ui.advance_cursor_after_rect(egui::Rect::from_min_size(
            top_left,
            egui::vec2(total, height),
        ));
        action
    }

    /// Today's planned rides on intervals.icu, each with a button to get it.
    fn planned_today(&self, ui: &mut Ui, importing: bool) -> Option<LibraryAction> {
        let planned = self.planned.as_ref()?;
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Today on intervals.icu:").strong());
            match &planned.state {
                PlannedState::Loading => {
                    ui.spinner();
                    ui.label("looking…");
                }
                PlannedState::Failed(why) => {
                    ui.label(error_text(ui, why));
                }
                PlannedState::Ready(rides) if rides.is_empty() => {
                    ui.label("no ride planned.");
                }
                PlannedState::Ready(rides) => {
                    for ride in rides {
                        let text = match ride.seconds {
                            Some(seconds) => {
                                format!("{} ({})", ride.name, duration_text(seconds))
                            }
                            None => ride.name.clone(),
                        };
                        ui.label(text);
                        if planned.getting == Some(ride.event_id) {
                            ui.spinner();
                        } else {
                            let free = planned.getting.is_none() && !importing;
                            if ui.add_enabled(free, Button::new("Get it")).clicked() {
                                action = Some(LibraryAction::GetPlanned(ride.clone()));
                            }
                        }
                    }
                }
            }
            if !matches!(planned.state, PlannedState::Loading) && ui.button("Look again").clicked()
            {
                action = Some(LibraryAction::RefreshPlanned);
            }
        });
        if let Some((text, failed)) = &planned.message {
            let text = RichText::new(text);
            ui.label(if *failed {
                text.color(ui.visuals().error_fg_color)
            } else {
                text
            });
        }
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
                            accessible_name(
                                ui.add(
                                    DragValue::new(&mut self.ftp_for_watts)
                                        .range(50..=600)
                                        .suffix(" W"),
                                ),
                                "FTP the files were written for",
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
                                ui.label(error_text(
                                    ui,
                                    format!("{}: {}", failure.file, failure.error),
                                ));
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

    /// The workouts as the search sees them.
    fn rows(&self) -> Vec<Row<'_>> {
        self.workouts
            .iter()
            .map(|loaded| Row {
                name: loaded
                    .workout
                    .as_ref()
                    .map_or(loaded.relative.as_str(), |w| w.name.as_str()),
                path: &loaded.relative,
                stats: loaded.stats.as_ref(),
            })
            .collect()
    }

    /// The workouts as a table, with the filters above it.
    fn list(&mut self, ui: &mut Ui) -> Option<LibraryAction> {
        accessible_name(
            ui.add(
                TextEdit::singleline(&mut self.query.text)
                    .hint_text("Filter by name")
                    .desired_width(f32::INFINITY),
            ),
            "Filter by name",
        );
        let folder_names = folders(&self.rows());
        let mut problems = Vec::new();
        ui.horizontal_wrapped(|ui| {
            // Only once there are folders: with every workout loose, it would have nothing
            // to choose.
            if folder_names.iter().any(|f| !f.is_empty()) {
                folder_menu(ui, &mut self.query.folder, &folder_names);
            }
            let ranges = &mut self.ranges;
            self.query.minutes = range_boxes(ui, "Minutes", &mut ranges.minutes, &mut problems);
            self.query.tss = range_boxes(ui, "TSS", &mut ranges.tss, &mut problems);
            self.query.intensity_factor =
                range_boxes(ui, "IF", &mut ranges.intensity_factor, &mut problems);
            // A combo box doesn't wrap by itself: start a new row when it and Clear don't
            // fit, or they push past the list into the preview.
            // (`available_width` here is the whole row's, so measure from the cursor.)
            let clear_width = 64.0;
            let left_on_row = ui.max_rect().right() - ui.cursor().min.x;
            if left_on_row < ui.spacing().combo_width + clear_width {
                ui.end_row();
            }
            ComboBox::from_id_salt("tag filter")
                .selected_text(self.query.tag.map_or("Any tag", Tag::name))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.query.tag, None, "Any tag");
                    for tag in Tag::ALL {
                        ui.selectable_value(&mut self.query.tag, Some(tag), tag.name());
                    }
                });
            if ui.button("Clear").clicked() {
                self.query = Query {
                    sort: self.query.sort,
                    descending: self.query.descending,
                    ..Query::default()
                };
                self.ranges = RangeText::default();
            }
        });
        for problem in problems {
            ui.label(error_text(ui, problem));
        }

        let rows = self.rows();
        let shown = search(&rows, &self.query);
        ui.label(
            RichText::new(format!(
                "{} of {} workouts, at an FTP of {} W",
                shown.len(),
                self.workouts.len(),
                self.ftp_watts
            ))
            .weak(),
        );

        let spacing = ui.spacing().item_spacing.x;
        let fixed: f32 = NUMBER_COLUMNS.iter().map(|c| c.2 + spacing).sum();
        let name_width = (ui.available_width() - fixed).max(NAME_MIN_WIDTH);
        let height = ui.spacing().interact_size.y;
        ui.horizontal(|ui| {
            let widths = std::iter::once((Column::Name, "Name", name_width))
                .chain(NUMBER_COLUMNS.iter().copied());
            for (column, title, width) in widths {
                let arrow = match (self.query.sort == column, self.query.descending) {
                    (false, _) => "",
                    (true, false) => " \u{23F6}",
                    (true, true) => " \u{23F7}",
                };
                let mut header =
                    Button::new(RichText::new(format!("{title}{arrow}")).strong()).frame(false);
                if column == Column::Name {
                    // An empty right text pushes the title to the left, like the names.
                    header = header.right_text("");
                }
                if ui.add_sized([width, height], header).clicked() {
                    self.query.sort_by(column);
                }
            }
        });
        ui.separator();
        // Every row is drawn, so the arrow keys can move past the ones in view.
        let marker_width = 24.0;
        let mut action = None;
        let row_id = |relative: &str| egui::Id::new(("workout row", relative.to_string()));
        let ids: Vec<egui::Id> = shown
            .iter()
            .map(|&index| row_id(&self.workouts[index].relative))
            .collect();
        arrow_keys_in_list(ui, &ids);
        ScrollArea::vertical()
            .id_salt("workout list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for &index in &shown {
                    let loaded = &self.workouts[index];
                    let selected = self.selected.as_deref() == Some(loaded.relative.as_str());
                    let (name, marker, hover) = name_cell(loaded, ui.visuals());
                    let numbers = number_cells(loaded.stats.as_ref());
                    let spoken = row_name(loaded, &numbers);
                    let mut cells = vec![
                        Cell::new(name, name_width - marker_width - spacing, Align::Min),
                        Cell::new(marker, marker_width, Align::Max),
                    ];
                    for ((_, _, width), text) in NUMBER_COLUMNS.iter().zip(numbers) {
                        cells.push(Cell::new(text, *width, Align::Center));
                    }
                    let id = row_id(&loaded.relative);
                    let row = table_row(ui, id, selected, cells, &spoken).on_hover_text(hover);
                    if row.clicked() || row.gained_focus() {
                        self.selected = Some(loaded.relative.clone());
                    }
                    // A double-click rides it, as "Ride in ERG" does.
                    if row.double_clicked() && self.trainer_connected {
                        if let Ok(workout) = &loaded.workout {
                            action = Some(LibraryAction::Ride(workout.clone()));
                        }
                    }
                }
            });
        action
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
                ui.label(error_text(ui, format!("Can't be used: {error}")));
                ui.label(
                    "Fix it in the builder, or in a text editor and press Refresh, or import \
                     the original again.",
                );
                let edit = ui.horizontal(|ui| ui.button("Edit").clicked()).inner;
                return edit.then(|| LibraryAction::Edit(loaded.relative.clone()));
            }
        };

        let mut action = None;
        heading_role(&ui.label(RichText::new(&workout.name).heading()));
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
        workout_chart(ui, workout, self.ftp_watts, &self.zones, 110.0);
        if let Some(stats) = &loaded.stats {
            ui.label(stats_text(stats, self.ftp_watts));
            zone_table(ui, "library zones", stats, &self.zones);
            for note in stats_notes(stats) {
                ui.label(RichText::new(note).weak());
            }
        }
        for high in &loaded.high_steps {
            ui.label(warning_text(
                ui,
                high_step_text(high, self.steady_max_watts),
            ));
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
            if ui.button("Edit").clicked() {
                action = Some(LibraryAction::Edit(loaded.relative.clone()));
            }
            if ui.button("Export .mrc…").clicked() {
                action = Some(LibraryAction::ExportMrc(workout.clone()));
            }
            if !self.trainer_connected {
                ui.label(error_text(ui, "Connect the trainer first."));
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
                        let text = if loaded.high_steps.iter().any(|h| h.step == number) {
                            RichText::new(text)
                                .monospace()
                                .color(ui.visuals().warn_fg_color)
                        } else {
                            RichText::new(text).monospace()
                        };
                        ui.add(egui::Label::new(text).truncate());
                    }
                }
            });
        action
    }
}

/// How long a workout is: "1h 05m", plus "+ laps" if a step waits for Skip.
pub(super) fn length_text(workout: &Workout) -> String {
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

/// The name cell: the workout's name, amber with "⚠" if it goes above the steady max, or
/// its file in red with "✖" if it can't be used (the mark, so it isn't colour alone);
/// and what hovering over it shows.
fn name_cell(loaded: &LoadedWorkout, visuals: &egui::Visuals) -> (RichText, RichText, String) {
    match &loaded.workout {
        Ok(workout) if loaded.high_steps.is_empty() => (
            RichText::new(&workout.name),
            RichText::new(""),
            loaded.relative.clone(),
        ),
        Ok(workout) => (
            RichText::new(&workout.name).color(visuals.warn_fg_color),
            RichText::new("⚠").color(visuals.warn_fg_color),
            format!("{}\nGoes above the steady max", loaded.relative),
        ),
        Err(error) => (
            RichText::new(&loaded.relative).color(visuals.error_fg_color),
            RichText::new("✖").color(visuals.error_fg_color),
            format!("Can't be used: {error}"),
        ),
    }
}

/// What a screen reader says for a row: the name, any flag, and each number with its
/// column.
fn row_name(loaded: &LoadedWorkout, numbers: &[String; 5]) -> String {
    let mut spoken = match &loaded.workout {
        Ok(workout) if loaded.high_steps.is_empty() => workout.name.clone(),
        Ok(workout) => format!("{}, goes above the steady max", workout.name),
        Err(_) => format!("{}, can't be used", loaded.relative),
    };
    for ((_, column, _), text) in NUMBER_COLUMNS.iter().zip(numbers) {
        if !text.is_empty() {
            spoken.push_str(&format!(", {column} {text}"));
        }
    }
    spoken
}

/// Time, TSS, IF, NP and tag as the table shows them; blank where there's nothing.
fn number_cells(stats: Option<&WorkoutStats>) -> [String; 5] {
    let Some(stats) = stats else {
        return Default::default();
    };
    let time = match (stats.seconds, stats.has_laps) {
        (0, true) => "laps".to_string(),
        (seconds, true) => format!("{}+", duration_text(seconds)),
        (seconds, false) => duration_text(seconds),
    };
    let dash = || "\u{2013}".to_string();
    [
        time,
        format!("{}", shown_tss(stats)),
        shown_intensity_factor(stats).map_or_else(dash, |f| format!("{f:.2}")),
        stats
            .normalized_watts
            .map_or_else(dash, |np| format!("{np:.0}")),
        stats.tag.map_or_else(dash, |tag| tag.name().to_string()),
    ]
}

/// "TSS 64, IF 0.80, NP 160 W at an FTP of 200 W. Tag: Sweet Spot."
pub(super) fn stats_text(stats: &WorkoutStats, ftp_watts: u16) -> String {
    match (stats.intensity_factor, stats.normalized_watts) {
        (Some(factor), Some(np)) => format!(
            "TSS {}, IF {factor:.2}, NP {np:.0} W at an FTP of {ftp_watts} W. Tag: {}.",
            shown_tss(stats),
            stats.tag.map_or("none", Tag::name)
        ),
        _ => "No power targets, so no TSS, IF, NP or zones.".to_string(),
    }
}

/// One row per zone the workout spends time in: "Z2 Endurance", "55-75%", "20m".
pub(super) fn zone_rows(stats: &WorkoutStats, zones: &ZoneBounds) -> Vec<[String; 3]> {
    stats
        .zone_seconds
        .iter()
        .enumerate()
        .filter(|(_, &seconds)| seconds > 0)
        .map(|(zone, &seconds)| {
            [
                format!("Z{} {}", zone + 1, ZONE_NAMES[zone]),
                zones.range_text(zone),
                duration_text(seconds),
            ]
        })
        .collect()
}

/// Time in each zone as a table: the zone, its range and the time, numbers right-aligned.
pub(super) fn zone_table(ui: &mut Ui, id: &str, stats: &WorkoutStats, zones: &ZoneBounds) {
    egui::Grid::new(id)
        .num_columns(3)
        .spacing([16.0, 2.0])
        .show(ui, |ui| {
            for [zone, range, time] in zone_rows(stats, zones) {
                ui.label(zone);
                for number in [range, time] {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(number);
                    });
                }
                ui.end_row();
            }
        });
}

/// What the numbers leave out.
pub(super) fn stats_notes(stats: &WorkoutStats) -> Vec<String> {
    let mut notes = Vec::new();
    let free = stats.seconds - stats.target_seconds;
    if free > 0 && stats.target_seconds > 0 {
        notes.push(format!(
            "{} of free riding isn't in TSS, IF, NP or zones.",
            duration_text(free)
        ));
    }
    if stats.has_laps {
        notes.push("Lap steps aren't counted: they last until you skip them.".to_string());
    }
    notes
}

/// Two boxes for a range, read as numbers; empty is open, and anything else is a problem.
/// What the folder menu calls a folder.
fn folder_label(folder: &str) -> &str {
    if folder.is_empty() {
        "Not in a folder"
    } else {
        folder
    }
}

/// The menu that shows one folder of `workouts/`, or every workout.
fn folder_menu(ui: &mut Ui, chosen: &mut Option<String>, folders: &[String]) {
    let selected = chosen.as_deref().map_or("Any folder", folder_label);
    let response = ComboBox::from_id_salt("folder filter")
        .selected_text(selected)
        .show_ui(ui, |ui| {
            ui.selectable_value(chosen, None, "Any folder");
            for folder in folders {
                ui.selectable_value(chosen, Some(folder.clone()), folder_label(folder));
            }
        })
        .response;
    accessible_name(response, "Folder");
}

fn range_boxes(
    ui: &mut Ui,
    label: &str,
    text: &mut [String; 2],
    problems: &mut Vec<String>,
) -> Bounds {
    ui.label(label);
    let mut ends = [None, None];
    for (end, hint) in ["min", "max"].into_iter().enumerate() {
        if end == 1 {
            ui.label("to");
        }
        accessible_name(
            ui.add(
                TextEdit::singleline(&mut text[end])
                    .hint_text(hint)
                    .desired_width(36.0),
            ),
            format!("{label} {hint}"),
        );
        match parse_bound(&text[end]) {
            Ok(value) => ends[end] = value,
            Err(problem) => problems.push(format!("{label}: {problem}.")),
        }
    }
    Bounds {
        min: ends[0],
        max: ends[1],
    }
}

pub(super) fn high_step_text(high: &HighStep, steady_max_watts: u16) -> String {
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

pub(super) fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 {
        one
    } else {
        many
    }
}

#[cfg(test)]
mod tests {
    /// The screen in one egui context, a frame at a time.
    struct Harness {
        ctx: egui::Context,
        frame: u32,
    }

    impl Harness {
        fn new() -> Self {
            let ctx = egui::Context::default();
            crate::ui::theme::install(&ctx);
            Self { ctx, frame: 0 }
        }

        /// One frame with these input events: the action, and the chosen workout after it.
        fn step(
            &mut self,
            screen: &mut WorkoutLibraryScreen,
            events: Vec<egui::Event>,
        ) -> (Option<LibraryAction>, Option<String>) {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                time: Some(f64::from(self.frame) * 0.05),
                events,
                ..Default::default()
            };
            self.frame += 1;
            let mut action = LibraryAction::None;
            let _ = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| action = screen.show(ui));
            });
            let action = (!matches!(action, LibraryAction::None)).then_some(action);
            (action, screen.selected.clone())
        }
    }

    /// Where a row's name is drawn, found in a first frame.
    fn name_position(screen: &mut WorkoutLibraryScreen, name: &str) -> egui::Pos2 {
        let ctx = egui::Context::default();
        crate::ui::theme::install(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                screen.show(ui);
            });
        });
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == name => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{name} isn't drawn"))
    }

    fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![egui::Event::PointerMoved(pos), button(true), button(false)]
    }

    fn key(key: egui::Key) -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    #[test]
    fn a_double_click_rides_the_workout_in_erg() {
        let mut screen = screen();
        let at = name_position(&mut screen, "Sprints");
        let mut ui = Harness::new();
        ui.step(&mut screen, vec![]);
        // The first click chooses it; the second, soon after, rides it.
        let (action, selected) = ui.step(&mut screen, click_at(at));
        assert!(action.is_none(), "{action:?}");
        assert_eq!(selected.as_deref(), Some("tr/Sprints.txt"));
        ui.step(&mut screen, vec![]);
        let (action, _) = ui.step(&mut screen, click_at(at));
        assert!(
            matches!(&action, Some(LibraryAction::Ride(w)) if w.name == "Sprints"),
            "{action:?}"
        );
    }

    fn double_click_actions(screen: &mut WorkoutLibraryScreen, name: &str) -> Vec<LibraryAction> {
        let at = name_position(screen, name);
        let mut ui = Harness::new();
        [vec![], click_at(at), vec![], click_at(at), vec![]]
            .into_iter()
            .filter_map(|events| ui.step(screen, events).0)
            .collect()
    }

    #[test]
    fn a_double_click_without_a_trainer_only_chooses() {
        let mut screen = screen();
        screen.trainer_connected = false;
        let actions = double_click_actions(&mut screen, "Sprints");
        assert!(actions.is_empty(), "{actions:?}");
        assert_eq!(screen.selected.as_deref(), Some("tr/Sprints.txt"));
    }

    #[test]
    fn a_double_click_on_a_broken_file_does_nothing() {
        let mut screen = screen();
        let actions = double_click_actions(&mut screen, "broken.txt");
        assert!(actions.is_empty(), "{actions:?}");
    }

    #[test]
    fn tab_reaches_the_rows_and_the_arrows_move_row_by_row() {
        let mut screen = screen();
        let mut ui = Harness::new();
        ui.step(&mut screen, vec![]);
        let mut first = None;
        for _ in 0..40 {
            first = ui.step(&mut screen, key(egui::Key::Tab)).1;
            if first.is_some() {
                break;
            }
        }
        let first = first.expect("Tab never reached a row");
        // egui moves the focus at the end of the frame the key came in.
        ui.step(&mut screen, key(egui::Key::ArrowDown));
        let below = ui.step(&mut screen, vec![]).1.unwrap();
        assert_ne!(first, below, "ArrowDown didn't move to the next row");
        ui.step(&mut screen, key(egui::Key::ArrowUp));
        let (_, back) = ui.step(&mut screen, vec![]);
        assert_eq!(back.as_deref(), Some(first.as_str()));
        // Tabbing onto a row and moving with the arrows never rides it.
        let (action, _) = ui.step(&mut screen, key(egui::Key::Space));
        assert!(action.is_none(), "{action:?}");
    }

    #[test]
    fn the_list_is_half_the_screen_unless_its_table_needs_more() {
        let spacing = 8.0;
        let table = NAME_MIN_WIDTH + NUMBER_COLUMNS.iter().map(|c| c.2 + spacing).sum::<f32>();
        // The default 1280-point window: half each.
        assert_eq!(list_width(1248.0, spacing), (1248.0 - spacing) / 2.0);
        // The 800-point minimum: the whole table, and the preview keeps its minimum.
        let narrow = list_width(768.0, spacing);
        assert_eq!(narrow, table);
        assert!(768.0 - spacing - narrow >= PREVIEW_MIN_WIDTH);
        // Narrower still (zoomed in): the preview's minimum wins.
        assert_eq!(
            list_width(600.0, spacing),
            600.0 - spacing - PREVIEW_MIN_WIDTH
        );
    }

    use super::*;
    use crate::metrics::workout_stats::workout_stats;
    use crate::storage::workout_files::{ImportFailure, ImportFile, ImportedFile};
    use crate::ui::render_check::{assert_shows, painted_text};
    use crate::workouts::types::{Block, Power, Step, Target};

    fn loaded(relative: &str, workout: Result<Workout, String>) -> LoadedWorkout {
        LoadedWorkout {
            relative: relative.to_string(),
            high_steps: Vec::new(),
            notes: Vec::new(),
            stats: workout
                .as_ref()
                .ok()
                .map(|w| workout_stats(w, 200, &ZoneSettings::default().bounds())),
            workout,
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
            "broken.txt",
            "Sprints",
            "30m+",
            "Anaerobic",
            "2 of 2 workouts, at an FTP of 200 W",
            "Name \u{23F6}",
            "TSS",
            "30m + laps, 10 steps",
            "Tag: Anaerobic.",
            "Z1 Active Recovery",
            "0-55%",
            "28m",
            "Z7 Neuromuscular",
            "150%+",
            "Lap steps aren't counted",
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

    #[test]
    fn the_numbers_read_as_the_table_and_preview_show_them() {
        let hour = Workout::from_steps(
            "FTP hour",
            vec![Step::seconds(
                3600,
                Target::Steady(Power::PercentFtp(100.0)),
            )],
        );
        let stats = workout_stats(&hour, 250, &ZoneSettings::default().bounds());
        assert_eq!(
            number_cells(Some(&stats)),
            ["1h", "100", "1.00", "250", "Threshold"].map(String::from)
        );
        assert_eq!(
            stats_text(&stats, 250),
            "TSS 100, IF 1.00, NP 250 W at an FTP of 250 W. Tag: Threshold."
        );
        assert!(stats_notes(&stats).is_empty());

        let free = Workout::from_steps(
            "Spin",
            vec![
                Step::seconds(600, Target::FreeRide),
                Step::lap(Target::FreeRide),
            ],
        );
        let stats = workout_stats(&free, 250, &ZoneSettings::default().bounds());
        assert_eq!(
            number_cells(Some(&stats)),
            ["10m+", "0", "\u{2013}", "\u{2013}", "\u{2013}"].map(String::from)
        );
        assert_eq!(
            stats_text(&stats, 250),
            "No power targets, so no TSS, IF, NP or zones."
        );
        assert_eq!(number_cells(None), <[String; 5]>::default());
    }

    #[test]
    fn a_filter_that_isnt_a_number_says_so_and_filters_hide_rows() {
        let mut screen = screen();
        screen.ranges.tss[0] = "lots".to_string();
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "TSS: \"lots\" isn't a number.");
        assert_shows(&texts, "2 of 2 workouts");

        screen.ranges.tss[0] = "1".to_string();
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "1 of 2 workouts");
        assert!(!texts.iter().any(|t| t == "broken.txt"));
    }

    #[test]
    fn the_folder_menu_shows_once_there_are_folders_and_filters_rows() {
        let mut screen = screen();
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Any folder");

        screen.query.folder = Some("tr".to_string());
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "1 of 2 workouts");
        assert!(!texts.iter().any(|t| t == "broken.txt"));

        screen.query.folder = Some(String::new());
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Not in a folder");
        assert_shows(&texts, "1 of 2 workouts");

        screen.workouts.retain(|w| w.relative == "broken.txt");
        screen.query.folder = None;
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert!(!texts.iter().any(|t| t == "Any folder"));
    }
}

#[cfg(test)]
mod planned_tests {
    use super::*;
    use crate::ui::render_check::{assert_shows, painted_text};

    fn ride(id: i64, name: &str, seconds: Option<u32>) -> PlannedWorkout {
        PlannedWorkout {
            event_id: id,
            name: name.to_string(),
            sport: Some("Ride".to_string()),
            seconds,
        }
    }

    #[test]
    fn todays_planned_rides_show_with_a_button_each_even_with_no_library() {
        let mut screen = WorkoutLibraryScreen {
            planned: Some(Planned {
                state: PlannedState::Ready(vec![
                    ride(1, "Sweet spot 3x15", Some(4500)),
                    ride(2, "Openers", None),
                ]),
                getting: None,
                message: Some(("Saved as intervals.icu/Openers.txt.".to_string(), false)),
            }),
            ..WorkoutLibraryScreen::default()
        };
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for needle in [
            "Today on intervals.icu:",
            "Sweet spot 3x15 (1h15m)",
            "Openers",
            "Get it",
            "Look again",
            "Saved as intervals.icu/Openers.txt.",
            "No workouts yet.",
        ] {
            assert_shows(&texts, needle);
        }

        screen.planned = Some(Planned {
            state: PlannedState::Failed("intervals.icu refused the API key".to_string()),
            ..Planned::default()
        });
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "intervals.icu refused the API key");

        screen.planned = None;
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert!(
            !texts.iter().any(|t| t.contains("intervals.icu")),
            "{texts:?}"
        );
    }
}
