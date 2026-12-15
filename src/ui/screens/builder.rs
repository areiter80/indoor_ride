//! The workout builder: shorthand typed in an editor and read as it's typed, with a live
//! chart and numbers, problems marked on their line, fitting to a length and changing the
//! intensity. The app opens and saves files; this screen holds the draft.

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Button, Color32, DragValue, FontId, Margin, RichText, ScrollArea, TextBuffer, TextEdit,
    TextStyle, Ui, Vec2, Visuals,
};

use crate::metrics::workout_stats::ZoneBounds;
use crate::storage::workout_edit::{target_relative, Editing, Saved, WorkoutText};
use crate::ui::chart::workout_chart;
use crate::workouts::draft::{analyse, fit_text, intensity_text, Analysis};
use crate::workouts::limits::StepLimits;
use crate::workouts::types::Workout;

use super::workout_library::{
    high_step_text, length_text, plural, stats_notes, stats_text, zone_lines, ERROR_RED,
    WARNING_AMBER,
};

/// Shown in an empty editor.
const EXAMPLE: &str = "# What the workout is for (a comment at the top is its description)
Warmup
- 10m ramp 50-75%

Main Set 3x
# cue: Stay seated
- 8m 88-93% 90rpm
- 4m 55%

Cooldown
- 8m ramp 65-45%";

/// The grammar, for the help under the editor.
const HELP: [(&str, &str); 12] = [
    ("- 10m 60%", "10 minutes at 60% of FTP"),
    (
        "- 1m30 88-93%",
        "a band: ERG holds the middle (1 minute 30 s)",
    ),
    ("- 8m ramp 50-75%", "a ramp from 50% to 75%"),
    (
        "- 30s 250w",
        "watts, which don't change with FTP (or 240-260w)",
    ),
    ("- 5m freeride", "no ERG: resistance mode"),
    ("- lap 60%", "lasts until you skip it"),
    ("- 4m 95% 90rpm", "a cadence target (or 85-95rpm)"),
    (
        "Main Set 3x",
        "a block, ridden 3 times; a blank line ends it",
    ),
    ("3x", "a block without a name"),
    ("# cue: Stay seated", "shown at the start of the next step"),
    ("# text", "a comment; at the top, the workout's description"),
    ("1h5m  12m  1m30  30s", "lengths"),
];

/// What the rider asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum BuilderAction {
    /// Leave the builder: nothing is unsaved, or the rider chose to drop it.
    Close,
    /// Quit the app: the rider chose to drop the unsaved draft.
    Quit,
    /// Save the draft. `overwrite` saves over the edited file even if it changed since it
    /// was opened.
    Save {
        overwrite: bool,
    },
    ExportMrc(Workout),
}

/// A rescale, undone while the text is still what it made.
#[derive(Debug, Clone)]
struct Undo {
    before: String,
    after: String,
}

/// The draft and what it says.
#[derive(Debug)]
pub struct BuilderScreen {
    pub name: String,
    pub text: String,
    /// The file being edited and its bytes when opened or last saved; None for a new
    /// workout.
    pub editing: Option<(String, Vec<u8>)>,
    pub limits: StepLimits,
    pub zones: ZoneBounds,
    /// What the last action did.
    pub notice: Option<String>,
    /// Why the last action failed.
    pub error: Option<String>,
    /// Saving was refused because the file changed since it was opened: why.
    pub changed_on_disk: Option<String>,
    /// The app was asked to quit with unsaved changes.
    pub confirm_quit: bool,
    saved_name: String,
    saved_text: String,
    /// The analysis, and the name and text it's of.
    analysis: Option<(String, String, Analysis)>,
    fit_minutes: u32,
    intensity_percent: i32,
    undo: Option<Undo>,
    confirm_leave: bool,
    /// The editor line of the step under the pointer on the chart.
    hover_line: Option<usize>,
    show_help: bool,
}

impl BuilderScreen {
    /// An empty draft.
    pub fn new_workout(limits: StepLimits, zones: ZoneBounds) -> Self {
        Self {
            name: String::new(),
            text: String::new(),
            editing: None,
            limits,
            zones,
            notice: None,
            error: None,
            changed_on_disk: None,
            confirm_quit: false,
            saved_name: String::new(),
            saved_text: String::new(),
            analysis: None,
            fit_minutes: 60,
            intensity_percent: 5,
            undo: None,
            confirm_leave: false,
            hover_line: None,
            show_help: false,
        }
    }

    /// A library file, to edit.
    pub fn open(file: WorkoutText, limits: StepLimits, zones: ZoneBounds) -> Self {
        let mut screen = Self::new_workout(limits, zones);
        screen.saved_name = file.name.clone();
        screen.saved_text = file.text.clone();
        screen.name = file.name;
        screen.text = file.text;
        screen.editing = Some((file.relative, file.bytes));
        if !file.notes.is_empty() {
            screen.notice = Some(file.notes.join(" "));
        }
        if let Some(stats) = &screen.analysis().stats {
            if stats.seconds >= 60 {
                screen.fit_minutes = (stats.seconds + 30) / 60;
            }
        }
        screen
    }

    /// Whether the name or text differ from what was opened or last saved.
    pub fn has_changes(&self) -> bool {
        self.text != self.saved_text || self.name.trim() != self.saved_name
    }

    /// The file being edited, for saving.
    pub fn editing(&self) -> Option<Editing<'_>> {
        self.editing
            .as_ref()
            .map(|(relative, bytes)| Editing { relative, bytes })
    }

    /// What the draft says now.
    pub fn analysis(&mut self) -> &Analysis {
        let stale = self
            .analysis
            .as_ref()
            .is_none_or(|(name, text, _)| *name != self.name || *text != self.text);
        if stale {
            let analysis = analyse(&self.text, &self.name, self.limits, &self.zones);
            self.analysis = Some((self.name.clone(), self.text.clone(), analysis));
        }
        &self.analysis.as_ref().expect("just set").2
    }

    /// Leave, or ask first if something is unsaved.
    pub fn request_close(&mut self) -> Option<BuilderAction> {
        if self.has_changes() {
            self.confirm_leave = true;
            None
        } else {
            Some(BuilderAction::Close)
        }
    }

    /// The app saved the draft.
    pub fn saved(&mut self, saved: Saved) {
        let before = self.editing.as_ref().map(|(relative, _)| relative.clone());
        self.notice = Some(match before {
            Some(old) if saved.new_file => format!(
                "Saved as a new workout, workouts/{}. workouts/{old} is as it was.",
                saved.relative
            ),
            _ => format!("Saved to workouts/{}.", saved.relative),
        });
        self.error = None;
        self.changed_on_disk = None;
        self.saved_name = saved.name.clone();
        self.saved_text = self.text.clone();
        self.name = saved.name;
        self.editing = Some((saved.relative, saved.bytes));
    }

    /// Fit the fixed-length steps into `fit_minutes`.
    pub fn apply_fit(&mut self) {
        let result = fit_text(
            &self.text,
            self.fit_minutes,
            self.limits.ftp_watts,
            &self.zones,
        );
        self.rescaled(result.map_err(|e| format!("Can't fit it: {e}")));
    }

    /// Make every target `intensity_percent` harder or easier.
    pub fn apply_intensity(&mut self) {
        if self.intensity_percent == 0 {
            return;
        }
        let result = intensity_text(&self.text, f64::from(self.intensity_percent));
        self.rescaled(result.map_err(|e| format!("Can't change the intensity: {e}")));
    }

    fn rescaled(&mut self, result: Result<(String, String), String>) {
        match result {
            Ok((text, what)) => {
                if text != self.text {
                    let before = std::mem::replace(&mut self.text, text);
                    self.undo = Some(Undo {
                        before,
                        after: self.text.clone(),
                    });
                }
                self.error = None;
                self.notice = Some(what);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Whether the last fit or intensity change can be undone: nothing was typed since.
    pub fn can_undo(&self) -> bool {
        self.undo.as_ref().is_some_and(|u| u.after == self.text)
    }

    /// Put the text back as it was before the last fit or intensity change.
    pub fn undo(&mut self) {
        if !self.can_undo() {
            return;
        }
        if let Some(undo) = self.undo.take() {
            self.text = undo.before;
            self.notice = Some("Undone.".to_string());
        }
    }

    pub fn show(&mut self, ui: &mut Ui) -> Option<BuilderAction> {
        let analysis = self.analysis().clone();
        let mut action = None;

        ui.horizontal(|ui| {
            if ui.button("⬅ Back").clicked() {
                action = self.request_close();
            }
            ui.heading(if self.editing.is_some() {
                "Edit workout"
            } else {
                "New workout"
            });
            ui.add_space(16.0);
            ui.label("Name");
            ui.add(
                TextEdit::singleline(&mut self.name)
                    .hint_text("Name the workout")
                    .desired_width(240.0),
            );
            let why_not = if !analysis.is_usable() {
                Some("Fix the problem in the workout first.")
            } else if self.name.trim().is_empty() {
                Some("Give the workout a name first.")
            } else {
                None
            };
            let save = ui.add_enabled(why_not.is_none(), Button::new("Save"));
            if save.clicked() {
                action = Some(BuilderAction::Save { overwrite: false });
            }
            if let Some(why) = why_not {
                save.on_disabled_hover_text(why);
            }
            if let Ok(workout) = &analysis.workout {
                if ui.button("Export .mrc…").clicked() {
                    let mut workout = workout.clone();
                    workout.name = match self.name.trim() {
                        "" => workout.name,
                        name => name.to_string(),
                    };
                    action = Some(BuilderAction::ExportMrc(workout));
                }
            }
            if self.has_changes() {
                ui.label(RichText::new("Unsaved changes").color(WARNING_AMBER));
            } else if self.editing.is_some() {
                ui.label(RichText::new("Saved").weak());
            }
        });
        ui.label(RichText::new(self.where_it_saves()).weak());

        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(ERROR_RED));
        }
        if let Some(notice) = &self.notice {
            ui.label(notice);
        }
        if let Some(why) = self.changed_on_disk.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(why).color(WARNING_AMBER));
                if ui.button("Save anyway").clicked() {
                    action = Some(BuilderAction::Save { overwrite: true });
                }
                if ui.button("Don't save").clicked() {
                    self.changed_on_disk = None;
                }
            });
        }
        if self.confirm_leave || self.confirm_quit {
            ui.horizontal_wrapped(|ui| {
                let quit = self.confirm_quit;
                let question = if quit {
                    "Quit without saving your changes?"
                } else {
                    "Leave without saving your changes?"
                };
                ui.label(RichText::new(question).color(WARNING_AMBER));
                if ui
                    .button(if quit {
                        "Quit without saving"
                    } else {
                        "Leave without saving"
                    })
                    .clicked()
                {
                    action = Some(if quit {
                        BuilderAction::Quit
                    } else {
                        BuilderAction::Close
                    });
                }
                if ui.button("Keep editing").clicked() {
                    self.confirm_leave = false;
                    self.confirm_quit = false;
                }
            });
        }
        ui.add_space(4.0);

        ui.columns(2, |columns| {
            self.editor(&mut columns[0], &analysis);
            let hovered = ScrollArea::vertical()
                .id_salt("builder side")
                .auto_shrink([false, false])
                .show(&mut columns[1], |ui| self.side(ui, &analysis))
                .inner;
            self.hover_line =
                hovered.and_then(|step| analysis.step_lines.get(step.wrapping_sub(1)).copied());
        });
        action
    }

    /// "Saves as workouts/…", and what happens to the file being edited.
    fn where_it_saves(&self) -> String {
        let editing = self.editing.as_ref().map(|(relative, _)| relative.as_str());
        match (target_relative(&self.name, editing), editing) {
            (None, _) => "Name it to save it in workouts/.".to_string(),
            (Some(target), Some(old)) if !target.eq_ignore_ascii_case(old) => {
                format!("Saves as a new workout, workouts/{target}; workouts/{old} stays as it is.")
            }
            (Some(target), _) => format!("Saves as workouts/{target}."),
        }
    }

    fn editor(&mut self, ui: &mut Ui, analysis: &Analysis) {
        let problem_line = analysis.problem_line();
        let high_lines: Vec<usize> = analysis.high_steps.iter().filter_map(|h| h.line).collect();
        let hover_line = self.hover_line;
        let visuals = ui.visuals().clone();
        let font = TextStyle::Monospace.resolve(ui.style());
        // Room under the editor for the problem line and the help.
        let reserve = if self.show_help {
            (ui.available_height() * 0.4).max(160.0)
        } else {
            60.0
        };
        let height = (ui.available_height() - reserve).max(160.0);

        ScrollArea::both()
            .id_salt("builder editor")
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let lines = self.text.split('\n').count().max(1);
                    let numbers: Vec<String> = (1..=lines).map(|n| format!("{n:>3}")).collect();
                    egui::Frame::NONE
                        .inner_margin(Margin::symmetric(0, 2))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(numbers.join("\n"))
                                        .font(font.clone())
                                        .color(visuals.weak_text_color()),
                                )
                                .selectable(false),
                            );
                        });
                    let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, _wrap: f32| {
                        let job = highlight(
                            buffer.as_str(),
                            &font,
                            &visuals,
                            problem_line,
                            hover_line,
                            &high_lines,
                        );
                        ui.fonts_mut(|fonts| fonts.layout_job(job))
                    };
                    let edited = ui.add(
                        TextEdit::multiline(&mut self.text)
                            .code_editor()
                            .desired_width(ui.available_width().max(200.0))
                            .min_size(Vec2::new(0.0, height - 8.0))
                            .hint_text(EXAMPLE)
                            .layouter(&mut layouter),
                    );
                    if edited.changed() {
                        // What the last save or rescale said no longer describes the text.
                        self.notice = None;
                        self.error = None;
                    }
                });
            });
        if let Err(problem) = &analysis.workout {
            let colour = if problem.line.is_some() {
                ERROR_RED
            } else {
                visuals.weak_text_color()
            };
            ui.label(RichText::new(problem.to_string()).color(colour));
        }
        let arrow = if self.show_help { "⏷" } else { "⏵" };
        ui.horizontal(|ui| {
            ui.toggle_value(&mut self.show_help, format!("{arrow} Shorthand help"));
        });
        if self.show_help {
            ScrollArea::vertical()
                .id_salt("builder help")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("builder help grid")
                        .num_columns(2)
                        .spacing([16.0, 2.0])
                        .show(ui, |ui| {
                            for (example, meaning) in HELP {
                                ui.label(RichText::new(example).monospace());
                                ui.label(meaning);
                                ui.end_row();
                            }
                        });
                });
        }
    }

    /// The chart, numbers and rescaling. Returns the step under the pointer on the chart.
    fn side(&mut self, ui: &mut Ui, analysis: &Analysis) -> Option<usize> {
        let mut hovered = None;
        match &analysis.workout {
            Ok(workout) => {
                hovered = workout_chart(ui, workout, self.limits.ftp_watts, &self.zones, 170.0);
                ui.label(format!(
                    "{}, {} {}",
                    length_text(workout),
                    workout.step_count(),
                    plural(workout.step_count(), "step", "steps")
                ));
                if let Some(stats) = &analysis.stats {
                    ui.label(stats_text(stats, self.limits.ftp_watts));
                    for line in zone_lines(stats, &self.zones) {
                        ui.label(RichText::new(line).monospace());
                    }
                    for note in stats_notes(stats) {
                        ui.label(RichText::new(note).weak());
                    }
                }
                for high in &analysis.high_steps {
                    let line = high
                        .line
                        .map(|l| format!(" (line {l})"))
                        .unwrap_or_default();
                    let text = high_step_text(&high.step, self.limits.steady_max_watts);
                    ui.label(RichText::new(format!("{text}{line}")).color(WARNING_AMBER));
                }
            }
            Err(_) => {
                ui.label(
                    RichText::new("The chart and numbers show once the workout reads.").weak(),
                );
            }
        }

        ui.separator();
        ui.label(RichText::new("Rescale").strong());
        ui.add_enabled_ui(analysis.reads, |ui| {
            ui.horizontal(|ui| {
                ui.label("Fit to");
                ui.add(
                    DragValue::new(&mut self.fit_minutes)
                        .range(1..=600)
                        .suffix(" min"),
                );
                if ui.button("Fit").clicked() {
                    self.apply_fit();
                }
            });
            ui.label(
                RichText::new(
                    "Recoveries, warm-up, cool-down and endurance steps (up to the top of \
                     zone 2) change first, to between half and double their length. The \
                     harder intervals change only if that isn't enough.",
                )
                .weak(),
            );
            ui.horizontal(|ui| {
                ui.label("Intensity");
                ui.add(
                    DragValue::new(&mut self.intensity_percent)
                        .range(-50..=50)
                        .custom_formatter(|n, _| format!("{n:+.0}%"))
                        .custom_parser(|s| {
                            s.trim().trim_end_matches('%').trim().parse::<f64>().ok()
                        }),
                );
                if ui.button("Apply").clicked() {
                    self.apply_intensity();
                }
            });
            ui.label(
                RichText::new("Every target, in % of FTP or watts. Free rides stay as they are.")
                    .weak(),
            );
        });
        if self.can_undo() {
            ui.horizontal(|ui| {
                if ui.button("Undo").clicked() {
                    self.undo();
                }
            });
        }
        hovered
    }
}

/// The editor's text in colour: comments faint, cues and headers set apart, the line with a
/// problem in red, high steps in amber, and the step under the chart's pointer shaded.
fn highlight(
    text: &str,
    font: &FontId,
    visuals: &Visuals,
    problem: Option<usize>,
    hover: Option<usize>,
    high: &[usize],
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let number = index + 1;
        let trimmed = line.trim();
        let mut colour = if let Some(comment) = trimmed.strip_prefix('#') {
            if comment
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("cue:")
            {
                visuals.hyperlink_color
            } else {
                visuals.weak_text_color()
            }
        } else if trimmed.starts_with('-') || trimmed.is_empty() {
            visuals.text_color()
        } else {
            visuals.strong_text_color()
        };
        let mut background = Color32::TRANSPARENT;
        if Some(number) == problem {
            colour = ERROR_RED;
            background = ERROR_RED.gamma_multiply(0.15);
        } else if high.contains(&number) {
            colour = WARNING_AMBER;
        }
        if Some(number) == hover {
            background = visuals.selection.bg_fill.gamma_multiply(0.6);
        }
        job.append(
            line,
            0.0,
            TextFormat {
                font_id: font.clone(),
                color: colour,
                background,
                ..Default::default()
            },
        );
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::render_check::{assert_shows, painted_text};

    const LIMITS: StepLimits = StepLimits {
        ftp_watts: 200,
        steady_max_watts: 300,
        ceiling_watts: 800,
        long_step_seconds: 60,
    };

    fn zones() -> ZoneBounds {
        ZoneBounds {
            tops: [55.0, 75.0, 90.0, 105.0, 120.0, 150.0],
            sweet_spot: (88.0, 94.0),
        }
    }

    fn painted(screen: &mut BuilderScreen) -> Vec<String> {
        painted_text(|ui| {
            screen.show(ui);
        })
    }

    fn opened(text: &str) -> BuilderScreen {
        BuilderScreen::open(
            WorkoutText {
                relative: "garmin/SST.txt".into(),
                name: "SST".into(),
                text: text.into(),
                bytes: text.as_bytes().to_vec(),
                notes: Vec::new(),
            },
            LIMITS,
            zones(),
        )
    }

    #[test]
    fn a_new_workout_starts_empty_and_says_how_to_begin() {
        let mut screen = BuilderScreen::new_workout(LIMITS, zones());
        let texts = painted(&mut screen);
        for needle in [
            "New workout",
            "Save",
            "Name it to save it in workouts/.",
            "No steps yet.",
            "Shorthand help",
            "The chart and numbers show once the workout reads.",
            "Fit to",
            "Intensity",
        ] {
            assert_shows(&texts, needle);
        }
        assert!(!screen.has_changes());
        assert_eq!(screen.request_close(), Some(BuilderAction::Close));
    }

    #[test]
    fn a_problem_shows_with_its_line() {
        let mut screen = BuilderScreen::new_workout(LIMITS, zones());
        screen.text = "Warmup\n- 10m ramp 50-75%\n- 5m 60x\n".into();
        let texts = painted(&mut screen);
        assert_shows(&texts, "Line 3: ");
        assert_shows(&texts, "Unsaved changes");
    }

    #[test]
    fn a_good_draft_shows_its_chart_numbers_and_high_steps() {
        let mut screen = opened("- 10m 60%\n\n3x\n- 20s 160%\n- 40s 50%\n");
        let texts = painted(&mut screen);
        for needle in [
            "Edit workout",
            "Saves as workouts/garmin/SST.txt.",
            "Saved",
            "FTP",
            "13m, 7 steps",
            "TSS ",
            "goes to 320 W",
            "(line 4)",
            "Export .mrc…",
        ] {
            assert_shows(&texts, needle);
        }
        // A new name saves a new file.
        screen.name = "SST long".into();
        let texts = painted(&mut screen);
        assert_shows(
            &texts,
            "Saves as a new workout, workouts/garmin/SST long.txt; workouts/garmin/SST.txt \
             stays as it is.",
        );
    }

    #[test]
    fn leaving_with_changes_asks_first() {
        let mut screen = opened("- 10m 60%\n");
        screen.text.push_str("- 5m 50%\n");
        assert!(screen.has_changes());
        assert_eq!(screen.request_close(), None);
        let texts = painted(&mut screen);
        assert_shows(&texts, "Leave without saving your changes?");
        assert_shows(&texts, "Keep editing");

        screen.confirm_quit = true;
        let texts = painted(&mut screen);
        assert_shows(&texts, "Quit without saving your changes?");
    }

    #[test]
    fn fitting_and_intensity_change_the_text_and_undo_puts_it_back() {
        let text = "# Keep\n- 10m 60%\n- 10m 100%\n- 10m 60%\n";
        let mut screen = opened(text);
        assert_eq!(screen.fit_minutes, 30);
        screen.fit_minutes = 40;
        screen.apply_fit();
        assert_eq!(screen.text, "# Keep\n- 15m 60%\n- 10m 100%\n- 15m 60%\n");
        assert!(screen
            .notice
            .as_deref()
            .unwrap()
            .starts_with("Fitted to 40 minutes"));
        assert!(screen.can_undo());
        screen.undo();
        assert_eq!(screen.text, text);
        assert!(!screen.can_undo());

        screen.apply_intensity();
        assert_eq!(screen.text, "# Keep\n- 10m 63%\n- 10m 105%\n- 10m 63%\n");
        // Typing after a change: undo would lose it, so it's not offered.
        screen.text.push_str("- 1m 50%\n");
        assert!(!screen.can_undo());

        screen.fit_minutes = 5;
        screen.apply_fit();
        assert!(screen
            .error
            .as_deref()
            .unwrap()
            .starts_with("Can't fit it: "));
    }

    #[test]
    fn saving_records_the_file_and_says_where() {
        let mut screen = opened("- 10m 60%\n");
        screen.name = "SST long".into();
        screen.text = "- 20m 60%\n".into();
        screen.saved(Saved {
            relative: "garmin/SST long.txt".into(),
            name: "SST long".into(),
            bytes: b"- 20m 60%\n".to_vec(),
            new_file: true,
        });
        assert_eq!(
            screen.notice.as_deref(),
            Some("Saved as a new workout, workouts/garmin/SST long.txt. workouts/garmin/SST.txt is as it was.")
        );
        assert!(!screen.has_changes());
        assert_eq!(screen.editing().unwrap().relative, "garmin/SST long.txt");
    }

    #[test]
    fn the_editor_marks_the_problem_line() {
        let visuals = Visuals::dark();
        let font = FontId::monospace(12.0);
        let job = highlight(
            "# c\n- 5m 60x\n# cue: Go\nMain\n",
            &font,
            &visuals,
            Some(2),
            None,
            &[],
        );
        let colours: Vec<Color32> = job.sections.iter().map(|s| s.format.color).collect();
        assert_eq!(
            colours,
            vec![
                visuals.weak_text_color(),
                ERROR_RED,
                visuals.hyperlink_color,
                visuals.strong_text_color()
            ]
        );
        assert_ne!(job.sections[1].format.background, Color32::TRANSPARENT);
    }

    #[test]
    fn the_hint_and_every_example_in_the_help_read() {
        use crate::workouts::shorthand::read_shorthand;
        read_shorthand(EXAMPLE, "Example").expect("the hint reads");
        for (example, _) in HELP {
            let text = if example.starts_with('-') {
                format!("{example}\n")
            } else if example.starts_with('#') || example.ends_with('x') {
                // A cue or a block header, with a step after it.
                format!("{example}\n- 1m 50%\n")
            } else {
                // The lengths.
                example
                    .split_whitespace()
                    .map(|length| format!("- {length} 50%\n"))
                    .collect()
            };
            read_shorthand(&text, "Help").unwrap_or_else(|e| panic!("{example}: {e}"));
        }
        for alternative in ["- 30s 240-260w\n", "- 4m 95% 85-95rpm\n"] {
            read_shorthand(alternative, "Help").unwrap_or_else(|e| panic!("{alternative}: {e}"));
        }
    }
}
