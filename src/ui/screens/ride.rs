//! The ride screen, made to be read from across the room: big numbers for power, the
//! target and the time left in the step, then heart rate, cadence and the times, the
//! step's cues and a look at the next step. The background takes the colour of the
//! target's zone. It renders what the ride controller reports and returns what the rider
//! asked for, by button or by key (the key map in `settings.toml`).

use egui::{Button, Color32, CornerRadius, Frame, Margin, RichText, Ui, WidgetText};

use crate::ai::Job;
use crate::ui::widgets::live;

use crate::metrics::debrief::{debrief, power_line, Outcome, RideDebrief, StepResult};
use crate::metrics::workout_stats::{ZoneBounds, ZONE_NAMES};
use crate::recording::fit_summary::RideSummary;
use crate::recording::types::RideSample;
use crate::ride::{NextStep, RidePhase, RideView, TrainerHold, WorkoutProgress};
use crate::storage::key_map::key_label;
use crate::storage::settings::{ButtonAction, ControllerSettings, KeySettings, RideKey};
use crate::ui::chart::{live_chart, ridden_segments, ride_chart, segments, Segment};
use crate::ui::format::clock;
use crate::ui::keys;
use crate::ui::screens::ride_summary::summary_grid;
use crate::ui::theme::big_numbers;
use crate::ui::theme::ride::{
    ERROR_TEXT, NEUTRAL, TEXT, WARNING_TEXT, ZONE_BACKGROUNDS as ZONE_COLOURS,
};
use crate::ui::upload_status::{show_lines, UploadLine};
use crate::workouts::types::Workout;

/// What the rider asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RideAction {
    Pause,
    Resume,
    SkipStep,
    End,
    DismissMessages,
    /// Scale the workout's targets by this many percent more (or less); in a heart-rate
    /// ride, move the target heart rate by this many bpm.
    ChangeIntensity(i16),
    ShiftUp,
    ShiftDown,
    /// The virtual road one step steeper.
    GradeUp,
    /// The virtual road one step flatter.
    GradeDown,
    /// ERG to gears mode, or back.
    SwitchMode,
    /// Leave the screen after the ride ended.
    Done,
    /// Ask Claude for the debrief again, after it failed.
    AskDebriefAgain,
}

/// Claude's debrief of a workout ride, while the AI features are on.
#[derive(Debug)]
pub enum Debrief {
    /// Waiting for Claude. The ride, written out, to ask again if it fails.
    Asking(Job<String>, String),
    Done(String),
    /// Why it failed, and the ride written out.
    Failed(String, String),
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

/// Ride screen state.
#[derive(Debug)]
pub struct RideScreen {
    /// Asking "End the ride?"
    confirm_end: bool,
    ftp_watts: u16,
    zones: ZoneBounds,
    keys: KeySettings,
    /// What a controller's buttons do.
    buttons: ControllerSettings,
    /// Controller presses not yet acted on: the button ids each sent together.
    presses: Vec<Vec<u8>>,
    /// The saved ride's totals, shown once it has ended.
    pub summary: Option<RideSummary>,
    /// Claude's debrief, under the totals. None while the AI features are off.
    pub debrief: Option<Debrief>,
    /// Where the saved ride's uploads are, under the totals; set by the app.
    pub uploads: Vec<UploadLine>,
    /// A workout ride's plan against what was ridden, once it has ended.
    pub plan_review: Option<PlanReview>,
    /// A workout ride's chart while riding; set by the app.
    pub live: Option<LiveChart>,
}

/// The workout's chart while it's ridden: where the rider is, and the power so far.
#[derive(Debug, Clone)]
pub struct LiveChart {
    segments: Vec<Segment>,
    end: String,
    /// Power in % of FTP at each plan second ridden, in runs broken where the plan jumped
    /// (a skipped step).
    runs: Vec<Vec<(f64, f64)>>,
    /// The last few seconds' power, for a smoother line.
    recent: Vec<f64>,
    last_elapsed: u32,
    ftp_watts: u16,
}

/// The live chart's power line averages this many seconds.
const LIVE_POWER_SECONDS: usize = 5;

impl LiveChart {
    pub fn new(workout: &Workout, ftp_watts: u16) -> Self {
        let end = if workout.has_laps() {
            format!("{}+", clock(workout.seconds()))
        } else {
            clock(workout.seconds())
        };
        Self {
            segments: segments(workout, ftp_watts),
            end,
            runs: Vec::new(),
            recent: Vec::new(),
            last_elapsed: 0,
            ftp_watts,
        }
    }

    /// Where the rider is, in plan seconds.
    pub fn position(&self, workout: &WorkoutProgress) -> f64 {
        let total = self.segments.last().map_or(0.0, |s| s.start + s.width);
        if workout.complete {
            return total;
        }
        match self.segments.get(workout.step.saturating_sub(1)) {
            Some(segment) => {
                segment.start + f64::from(workout.step_elapsed_seconds).min(segment.width)
            }
            None => total,
        }
    }

    /// Take this frame's view: a new second ridden adds to the power line.
    pub fn update(&mut self, view: &RideView) {
        let Some(workout) = &view.workout else {
            return;
        };
        if view.elapsed_seconds <= self.last_elapsed {
            return;
        }
        self.last_elapsed = view.elapsed_seconds;
        if workout.complete {
            return;
        }
        let Some(watts) = view.current.power_watts else {
            return;
        };
        let at = self.position(workout);
        let jumped = self
            .runs
            .last()
            .and_then(|run| run.last())
            .is_none_or(|&(last, _)| at < last || at - last > 3.0);
        if jumped {
            // A new run, smoothed from its own first second.
            self.runs.push(Vec::new());
            self.recent.clear();
        }
        self.recent
            .push(f64::from(watts) * 100.0 / f64::from(self.ftp_watts.max(1)));
        if self.recent.len() > LIVE_POWER_SECONDS {
            self.recent.remove(0);
        }
        let percent = self.recent.iter().sum::<f64>() / self.recent.len() as f64;
        if let Some(run) = self.runs.last_mut() {
            run.push((at, percent));
        }
    }

    pub fn runs(&self) -> &[Vec<(f64, f64)>] {
        &self.runs
    }
}

/// A workout ride, planned against ridden: the steps, the heart-rate drift and the chart.
#[derive(Debug, Clone)]
pub struct PlanReview {
    pub debrief: RideDebrief,
    segments: Vec<Segment>,
    power: Vec<(f64, f64)>,
    ftp_watts: u16,
}

/// The chart's power line averages this many seconds.
const POWER_LINE_SECONDS: usize = 10;

impl PlanReview {
    /// The review of a finished ride of `workout` (see `FinishedRide::lap_ends`).
    pub fn new(
        workout: &Workout,
        samples: &[RideSample],
        lap_ends: &[u32],
        ftp_watts: u16,
    ) -> Self {
        let debrief = debrief(workout, samples, lap_ends, ftp_watts);
        let ridden: Vec<u32> = debrief.steps.iter().map(|s| s.ridden_seconds).collect();
        let mut segments = ridden_segments(workout, ftp_watts, &ridden);
        // The riding after the workout, with no plan.
        if debrief.after_seconds > 0 {
            let start = segments.last().map_or(0.0, |s| s.start + s.width);
            segments.push(Segment {
                source: 0,
                start,
                width: f64::from(debrief.after_seconds),
                shape: crate::ui::chart::Level::FreeRide,
                is_lap: false,
                text: "after the workout".to_string(),
            });
        }
        Self {
            debrief,
            segments,
            power: power_line(samples, ftp_watts, POWER_LINE_SECONDS),
            ftp_watts,
        }
    }
}

impl RideScreen {
    /// A screen colouring targets by `zones` at `ftp_watts`, with the rider's keys and
    /// controller buttons.
    pub fn new(
        ftp_watts: u16,
        zones: ZoneBounds,
        keys: KeySettings,
        buttons: ControllerSettings,
    ) -> Self {
        Self {
            confirm_end: false,
            ftp_watts,
            zones,
            keys,
            buttons,
            presses: Vec::new(),
            summary: None,
            debrief: None,
            uploads: Vec::new(),
            plan_review: None,
            live: None,
        }
    }

    /// Render the screen. Returns what the rider asked for this frame, in order.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        title: &str,
        view: &RideView,
        save: &SaveStatus,
    ) -> Vec<RideAction> {
        let mut actions: Vec<RideAction> = ui
            .input(|input| keys::pressed(input, &self.keys))
            .into_iter()
            .filter_map(|key| self.on_key(key, view))
            .collect();
        for ids in std::mem::take(&mut self.presses) {
            let chosen = self.buttons.action_for_press(&ids, view.gears.is_some());
            if let Some(action) = chosen.and_then(|button| self.on_button(button, view)) {
                actions.push(action);
            }
        }
        if is_live(view.phase) {
            keys_only(ui);
        }

        let zone = target_zone(view, self.ftp_watts, &self.zones);
        Frame::new()
            .fill(zone.map_or(NEUTRAL, |zone| ZONE_COLOURS[zone]))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.style_mut().visuals = egui::Visuals::dark();
                ui.visuals_mut().override_text_color = Some(TEXT);
                // This screen sizes its text and buttons from the window, so it keeps
                // tight gaps between rows rather than the app's wider ones.
                ui.spacing_mut().item_spacing.y = 3.0;
                self.draw(ui, title, view, zone, save, &mut actions);
            });
        actions
    }

    fn draw(
        &mut self,
        ui: &mut Ui,
        title: &str,
        view: &RideView,
        zone: Option<usize>,
        save: &SaveStatus,
        actions: &mut Vec<RideAction>,
    ) {
        // The numbers grow with the window, for a TV across the room.
        let big = (ui.available_width() / 8.0)
            .min(ui.available_height() / 5.5)
            .clamp(40.0, 220.0);
        let medium = big * 0.5;
        let small = (big * 0.2).max(16.0);

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(title).size(small * 1.2).strong());
            if let Some(workout) = view.workout.as_ref().filter(|w| !w.complete) {
                ui.add_space(12.0);
                let step = format!("Step {} of {}", workout.step, workout.steps);
                ui.label(RichText::new(step).size(small * 1.2));
            }
            if let Some((text, colour)) = phase_banner(view.phase, view.pedal_to_go_rpm) {
                ui.add_space(12.0);
                let banner = ui.label(RichText::new(text).size(small * 1.2).strong().color(colour));
                live(&banner, view.phase == RidePhase::LinkLost);
            }
        });
        // Once the ride is over there's no mode to describe.
        if view.phase != RidePhase::Ended {
            ui.label(RichText::new(mode_line(view, zone)).size(small * 1.1));
        }
        ui.add_space(8.0);

        if let Some(summary) = self
            .summary
            .as_ref()
            .filter(|_| view.phase == RidePhase::Ended)
        {
            summary_grid(ui, summary, medium * 0.6);
            show_lines(ui, &self.uploads, small * 1.1);
            self.messages_and_controls(ui, view, save, small, actions);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.show_debrief(ui, small, actions);
                    if let Some(review) = &self.plan_review {
                        show_plan_review(ui, review, &self.zones, small);
                    }
                });
            return;
        }

        ui.columns(3, |columns| {
            let power = number(view.current.power_watts);
            tile(&mut columns[0], "POWER", &power, big, small);
            let (label, value) = target_tile(view);
            tile(&mut columns[1], label, &value, big, small);
            let (label, value) = step_tile(view.workout.as_ref());
            tile(&mut columns[2], label, &value, big, small);
        });
        ui.add_space(8.0);
        let count = if view.workout.is_some() { 4 } else { 3 };
        ui.columns(count, |columns| {
            let heart_rate = number(view.current.heart_rate_bpm);
            tile(&mut columns[0], "HEART RATE", &heart_rate, medium, small);
            let cadence = number(view.current.cadence_rpm);
            tile(&mut columns[1], "CADENCE", &cadence, medium, small);
            let ride_time = clock(view.elapsed_seconds);
            tile(&mut columns[2], "RIDE TIME", &ride_time, medium, small);
            if let Some(workout) = &view.workout {
                let left = clock(workout.remaining_seconds);
                tile(&mut columns[3], "WORKOUT LEFT", &left, medium, small);
            }
        });

        if let Some(workout) = &view.workout {
            ui.add_space(8.0);
            for cue in &workout.cues {
                ui.label(RichText::new(cue).size(medium * 0.6).strong());
            }
            if !workout.complete && workout.step_remaining_seconds.is_none() {
                let skip = key_label(self.keys.key(RideKey::SkipStep));
                let text = format!("Open-ended step: press {skip} or Skip step to move on.");
                ui.label(RichText::new(text).size(small * 1.1));
            }
            if let Some(next) = workout.next.filter(|_| !workout.complete) {
                ui.label(RichText::new(next_line(&next)).size(small * 1.1));
            }
            if let Some(live) = self.live.as_mut() {
                live.update(view);
                ui.add_space(6.0);
                let at = live.position(workout);
                live_chart(
                    ui,
                    &live.segments,
                    &live.runs,
                    at,
                    live.end.clone(),
                    self.ftp_watts,
                    &self.zones,
                    (small * 4.5).max(72.0),
                );
            }
        }

        self.messages_and_controls(ui, view, save, small, actions);
    }

    /// Claude's debrief, or that it's coming, or why it isn't.
    fn show_debrief(&mut self, ui: &mut Ui, small: f32, actions: &mut Vec<RideAction>) {
        let Some(debrief) = self.debrief.as_mut() else {
            return;
        };
        if let Debrief::Asking(job, report) = debrief {
            if let Some(result) = job.take() {
                *debrief = match result {
                    Ok(text) => Debrief::Done(text),
                    Err(e) => Debrief::Failed(e.to_string(), std::mem::take(report)),
                };
            }
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Debrief from Claude").size(small).strong());
        match debrief {
            Debrief::Asking(..) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Asking Claude…").size(small * 0.8));
                });
            }
            Debrief::Done(text) => {
                ui.label(RichText::new(text.as_str()).size(small * 0.8));
            }
            Debrief::Failed(why, _) => {
                ui.label(
                    RichText::new(why.as_str())
                        .size(small * 0.8)
                        .color(ERROR_TEXT),
                );
                if ui.add(button("Ask again", small * 0.8)).clicked() {
                    actions.push(RideAction::AskDebriefAgain);
                }
            }
        }
        ui.add_space(8.0);
    }

    fn messages_and_controls(
        &mut self,
        ui: &mut Ui,
        view: &RideView,
        save: &SaveStatus,
        small: f32,
        actions: &mut Vec<RideAction>,
    ) {
        if !view.messages.is_empty() {
            ui.add_space(8.0);
            Frame::new()
                .fill(Color32::from_black_alpha(170))
                .inner_margin(Margin::same(8))
                .corner_radius(CornerRadius::same(6))
                .show(ui, |ui| {
                    for message in &view.messages {
                        let text = RichText::new(&message.text).size(small);
                        let shown = ui.label(if message.is_error {
                            text.color(ERROR_TEXT)
                        } else {
                            text
                        });
                        live(&shown, false);
                    }
                    let dismiss = self.with_key("Dismiss messages", RideKey::DismissMessages);
                    if ui.add(button(dismiss, small)).clicked() {
                        actions.push(RideAction::DismissMessages);
                    }
                });
        }

        ui.add_space(12.0);
        self.controls(ui, view, save, small, actions);
    }

    /// The buttons, and which keys do what.
    fn controls(
        &mut self,
        ui: &mut Ui,
        view: &RideView,
        save: &SaveStatus,
        small: f32,
        actions: &mut Vec<RideAction>,
    ) {
        if view.phase == RidePhase::Ended {
            // One row, so the plan-and-ridden table below starts on screen.
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(save_line(save)).size(small));
                ui.add_space(12.0);
                if ui.add(button("Back to Home", small)).clicked() {
                    actions.push(RideAction::Done);
                }
            });
            return;
        }
        if self.confirm_end {
            ui.horizontal_wrapped(|ui| {
                let end = key_label(self.keys.key(RideKey::EndRide));
                let text = format!("End the ride and save it? Press {end} again, or");
                // White, not amber: amber is too faint on the zone 4 background.
                ui.label(RichText::new(text).size(small).strong().color(TEXT));
                if ui.add(button("End ride", small)).clicked() {
                    self.confirm_end = false;
                    actions.push(RideAction::End);
                }
                if ui.add(button("Keep riding", small)).clicked() {
                    self.confirm_end = false;
                }
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            match view.phase {
                RidePhase::Riding => {
                    let pause = self.with_key("Pause", RideKey::PauseResume);
                    if ui.add(button(pause, small)).clicked() {
                        actions.push(RideAction::Pause);
                    }
                }
                RidePhase::Paused => {
                    let resume = self.with_key("Resume", RideKey::PauseResume);
                    if ui.add(button(resume, small)).clicked() {
                        actions.push(RideAction::Resume);
                    }
                }
                RidePhase::Waiting => {
                    let start = self.with_key("Start now", RideKey::PauseResume);
                    if ui.add(button(start, small)).clicked() {
                        actions.push(RideAction::Resume);
                    }
                }
                _ => {}
            }
            let skip = self.with_key("Skip step", RideKey::SkipStep);
            if can_skip(view) && ui.add(button(skip, small)).clicked() {
                actions.push(RideAction::SkipStep);
            }
            if ui
                .add(button(self.with_key("End ride", RideKey::EndRide), small))
                .clicked()
            {
                self.confirm_end = true;
            }
        });
        if view.controls_trainer {
            ui.label(RichText::new(self.key_hint(view)).size(small * 0.8));
        }
    }

    /// The keys that change the ride, as one line.
    fn key_hint(&self, view: &RideView) -> String {
        let key = |action| key_label(self.keys.key(action));
        let (what, unit) = if view.heart_rate.is_some() {
            ("Target heart rate", " bpm")
        } else {
            ("Intensity", "%")
        };
        let mut hint = format!(
            "{what}: {} / {} for 1{unit}, {} / {} for 5{unit}.   ",
            key(RideKey::IntensityUp1),
            key(RideKey::IntensityDown1),
            key(RideKey::IntensityUp5),
            key(RideKey::IntensityDown5),
        );
        if view.gears.is_some() {
            hint.push_str(&format!(
                "Shift: {} / {}.   Grade: {} / {}.   ",
                key(RideKey::ShiftUp),
                key(RideKey::ShiftDown),
                key(RideKey::GradeUp),
                key(RideKey::GradeDown),
            ));
        }
        hint.push_str(&format!("ERG or gears: {}.", key(RideKey::SwitchMode)));
        hint
    }

    /// A button's text with its key, e.g. "Pause (Space)".
    fn with_key(&self, text: &str, action: RideKey) -> String {
        format!("{text} ({})", key_label(self.keys.key(action)))
    }

    /// A controller press, acted on at the next frame: the button ids it sent together.
    pub fn press(&mut self, ids: Vec<u8>) {
        self.presses.push(ids);
    }

    /// What a controller button asks for: as its key would, except that Pause only
    /// pauses and Resume only resumes.
    fn on_button(&mut self, button: ButtonAction, view: &RideView) -> Option<RideAction> {
        let applies = match button {
            ButtonAction::Key(_) => true,
            ButtonAction::Pause => view.phase == RidePhase::Riding,
            ButtonAction::Resume => matches!(view.phase, RidePhase::Paused | RidePhase::Waiting),
        };
        match button {
            _ if !applies => None,
            ButtonAction::Key(key) => self.on_key(key, view),
            ButtonAction::Pause | ButtonAction::Resume => self.on_key(RideKey::PauseResume, view),
        }
    }

    /// What a key press asks for. End needs two presses in a row; any other key in
    /// between calls the end off.
    fn on_key(&mut self, key: RideKey, view: &RideView) -> Option<RideAction> {
        if key != RideKey::EndRide {
            self.confirm_end = false;
        }
        if key == RideKey::DismissMessages {
            return Some(RideAction::DismissMessages);
        }
        if !is_live(view.phase) {
            return None;
        }
        // Waiting to start: only start by hand and end.
        if view.phase == RidePhase::Waiting
            && !matches!(key, RideKey::PauseResume | RideKey::EndRide)
        {
            return None;
        }
        let controls = view.controls_trainer;
        match key {
            RideKey::PauseResume => match view.phase {
                RidePhase::Riding => Some(RideAction::Pause),
                RidePhase::Paused | RidePhase::Waiting => Some(RideAction::Resume),
                _ => None,
            },
            RideKey::SkipStep => can_skip(view).then_some(RideAction::SkipStep),
            RideKey::IntensityUp1 => controls.then_some(RideAction::ChangeIntensity(1)),
            RideKey::IntensityDown1 => controls.then_some(RideAction::ChangeIntensity(-1)),
            RideKey::IntensityUp5 => controls.then_some(RideAction::ChangeIntensity(5)),
            RideKey::IntensityDown5 => controls.then_some(RideAction::ChangeIntensity(-5)),
            RideKey::ShiftUp => controls.then_some(RideAction::ShiftUp),
            RideKey::ShiftDown => controls.then_some(RideAction::ShiftDown),
            RideKey::GradeUp => controls.then_some(RideAction::GradeUp),
            RideKey::GradeDown => controls.then_some(RideAction::GradeDown),
            RideKey::SwitchMode => controls.then_some(RideAction::SwitchMode),
            RideKey::EndRide => {
                if self.confirm_end {
                    self.confirm_end = false;
                    Some(RideAction::End)
                } else {
                    self.confirm_end = true;
                    None
                }
            }
            RideKey::DismissMessages => Some(RideAction::DismissMessages),
        }
    }
}

/// The plan against the ride: how many steps were done, the chart, the heart-rate drift
/// of repeated efforts, and each step.
fn show_plan_review(ui: &mut Ui, review: &PlanReview, zones: &ZoneBounds, small: f32) {
    let debrief = &review.debrief;
    let (done, steps) = debrief.done();
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Planned and ridden").size(small).strong());
        ui.add_space(12.0);
        ui.label(RichText::new(format!("{done} of {steps} steps done.")).size(small * 0.8));
    });
    ride_chart(
        ui,
        &review.segments,
        &review.power,
        review.ftp_watts,
        zones,
        small * 6.0,
    );
    ui.label(
        RichText::new(
            "Blocks: the plan, as long as each step was ridden. Line: your power (10 s).",
        )
        .size(small * 0.6),
    );
    for drift in &debrief.drifts {
        ui.label(RichText::new(drift_line(drift)).size(small * 0.8));
    }
    ui.add_space(4.0);
    let text = |value: String| RichText::new(value).size(small * 0.7);
    egui::Grid::new("plan-review")
        .striped(true)
        .spacing([small * 0.8, 2.0])
        .show(ui, |ui| {
            for heading in [
                "#",
                "Step",
                "Plan",
                "Ridden",
                "Target",
                "Power",
                "Of target",
                "HR",
                "Cadence",
            ] {
                ui.label(text(heading.to_string()).strong());
            }
            ui.end_row();
            for step in &debrief.steps {
                ui.label(text(step.number.to_string()));
                ui.label(text(step.label.clone()));
                ui.label(text(step.plan.clone()));
                ui.label(text(ridden_text(step)));
                ui.label(text(watts(step.target_watts.or(step.planned_watts))));
                ui.label(text(watts(step.power_watts)));
                ui.label(text(
                    step.compliance_percent
                        .map_or_else(|| "--".to_string(), |p| format!("{p:.0}%")),
                ));
                ui.label(text(rounded(step.heart_rate_bpm)));
                ui.label(text(rounded(step.cadence_rpm)));
                ui.end_row();
            }
        });
    if debrief.after_seconds > 0 {
        ui.label(text(format!(
            "Then {} after the workout.",
            clock(debrief.after_seconds)
        )));
    }
}

/// How long a step was ridden, and how it ended if not as planned.
fn ridden_text(step: &StepResult) -> String {
    let ridden = clock(step.ridden_seconds);
    match (step.outcome, step.planned_seconds) {
        (Outcome::NotRidden, _) => "not ridden".to_string(),
        (Outcome::EndedDuring, Some(planned)) => {
            format!("{ridden} of {} (ride ended)", clock(planned))
        }
        (Outcome::EndedDuring, None) => format!("{ridden} (ride ended)"),
        (Outcome::SkippedEarly, Some(planned)) => {
            format!("{ridden} of {} (skipped)", clock(planned))
        }
        _ => ridden,
    }
}

/// e.g. "Main Set, 3m 100%: heart rate 150 to 165 bpm over 3 rounds (+15 bpm), 11% more
/// beats per watt."
pub fn drift_line(drift: &crate::metrics::debrief::Drift) -> String {
    let (first, last) = (drift.rounds[0], drift.rounds[drift.rounds.len() - 1]);
    let per_watt = if drift.change_percent.abs() < 0.5 {
        "the same beats per watt".to_string()
    } else if drift.change_percent > 0.0 {
        format!("{:.0}% more beats per watt", drift.change_percent)
    } else {
        format!("{:.0}% fewer beats per watt", -drift.change_percent)
    };
    format!(
        "Heart-rate drift, {}, {}: {:.0} to {:.0} bpm over {} rounds ({:+.0} bpm), {per_watt}.",
        drift.block,
        drift.plan,
        first.heart_rate_bpm,
        last.heart_rate_bpm,
        drift.rounds.len(),
        drift.change_bpm
    )
}

fn watts(value: Option<f64>) -> String {
    value.map_or_else(|| "--".to_string(), |w| format!("{w:.0} W"))
}

fn rounded(value: Option<f64>) -> String {
    value.map_or_else(|| "--".to_string(), |v| format!("{v:.0}"))
}

/// Whether the ride is under way, so its keys act on the trainer.
fn is_live(phase: RidePhase) -> bool {
    matches!(
        phase,
        RidePhase::Waiting | RidePhase::Riding | RidePhase::Paused | RidePhase::LinkLost
    )
}

/// During a ride only the key map acts on keys. egui lets Tab and the arrows move
/// keyboard focus to a button and Space or Enter press it, so one press of Space (pause)
/// could also press Skip step. No button keeps focus, and Space and Enter don't reach
/// the buttons; the mouse and VoiceOver still press them.
fn keys_only(ui: &Ui) {
    ui.memory_mut(egui::Memory::stop_text_input);
    ui.ctx().input_mut(|input| {
        input.events.retain(|event| {
            !matches!(
                event,
                egui::Event::Key {
                    key: egui::Key::Space | egui::Key::Enter,
                    ..
                }
            )
        });
    });
}

/// A button big enough to hit from the bike, with a white edge that stands out on every
/// zone colour.
fn button(text: impl Into<String>, size: f32) -> Button<'static> {
    Button::new(WidgetText::from(RichText::new(text.into()).size(size)))
        .min_size(egui::vec2(size * 4.0, size * 2.0))
        .stroke(egui::Stroke::new(2.0_f32, TEXT))
}

/// A label over a big number.
fn tile(ui: &mut Ui, label: &str, value: &str, size: f32, label_size: f32) {
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(label).size(label_size));
        ui.label(
            RichText::new(value)
                .font(egui::FontId::new(size, big_numbers()))
                .strong(),
        );
    });
}

/// The zone (0 is zone 1) of the ERG target being held while riding a workout; None
/// when paused, outside ERG (in gears the rider sets the power), or once the workout is
/// complete. The background takes its colour.
fn target_zone(view: &RideView, ftp_watts: u16, zones: &ZoneBounds) -> Option<usize> {
    let complete = view.workout.as_ref().is_some_and(|w| w.complete);
    if view.phase != RidePhase::Riding
        || !view.controls_trainer
        || view.spiral
        || view.gears.is_some()
        || complete
    {
        return None;
    }
    match view.hold {
        Some(TrainerHold::Power(watts)) => Some(zones.zone_of(f64::from(watts), ftp_watts).min(6)),
        _ => None,
    }
}

fn phase_banner(phase: RidePhase, pedal_to_go_rpm: Option<u8>) -> Option<(String, Color32)> {
    let text = match (phase, pedal_to_go_rpm) {
        (RidePhase::Ready | RidePhase::Riding, _) => return None,
        (RidePhase::Waiting, Some(rpm)) => {
            format!("START PEDALING: the clock starts at {rpm} rpm")
        }
        (RidePhase::Waiting, None) => "WAITING: press Resume to start".to_string(),
        (RidePhase::Paused, Some(rpm)) => format!("PAUSED: pedal at {rpm} rpm to carry on"),
        (RidePhase::Paused, None) => "PAUSED".to_string(),
        (RidePhase::LinkLost, _) => {
            return Some((
                "TRAINER CONNECTION LOST: the clock is stopped".to_string(),
                ERROR_TEXT,
            ))
        }
        (RidePhase::Ended, _) => "ENDED".to_string(),
    };
    Some((text, WARNING_TEXT))
}

/// How the trainer is being controlled, in words.
fn mode_line(view: &RideView, zone: Option<usize>) -> String {
    if !view.controls_trainer {
        return "Free ride: the trainer isn't controlled.".to_string();
    }
    let free_ride_step = view
        .workout
        .as_ref()
        .is_some_and(|w| w.free_ride && !w.complete);
    let mode = match (view.hold, view.gears, view.heart_rate) {
        (Some(TrainerHold::Power(watts)), _, _) if view.phase == RidePhase::Paused => {
            format!("Paused: the trainer holds an easy {watts} W.")
        }
        (Some(TrainerHold::Resistance(percent)), _, _) if view.phase == RidePhase::Waiting => {
            format!("Waiting to start: a light load ({percent}% resistance) to spin up against.")
        }
        _ if view.spiral => {
            "Spiral protection: ERG let go until your cadence comes back up.".to_string()
        }
        (_, Some(gears), _) => {
            let what = if free_ride_step {
                "Free-ride step in gears"
            } else {
                "Gears"
            };
            format!(
                "{what}: gear {} of {}, grade {:.1}%, {:.1} km/h.",
                gears.gear, gears.gears, gears.grade_percent, gears.speed_kmh
            )
        }
        (Some(TrainerHold::Power(watts)), _, _) if view.ramping => {
            format!("ERG: ramping up, now {watts} W.")
        }
        (Some(TrainerHold::Power(watts)), _, Some(hold)) if hold.lost => format!(
            "Heart rate: target {} bpm, no heart rate, holding {watts} W.",
            hold.target_bpm
        ),
        (Some(TrainerHold::Power(watts)), _, Some(hold)) => format!(
            "Heart rate: target {} bpm, holding {watts} W.",
            hold.target_bpm
        ),
        (Some(TrainerHold::Power(_)), _, None) => match zone {
            Some(zone) => format!("ERG: zone {}, {}.", zone + 1, ZONE_NAMES[zone]),
            None => "ERG.".to_string(),
        },
        (Some(TrainerHold::Resistance(percent)), _, _) => format!("Resistance {percent}%."),
        (None, _, _) => "ERG: no target in force.".to_string(),
    };
    if view.intensity_percent == 100 {
        mode
    } else {
        format!("{mode}   Intensity {}%.", view.intensity_percent)
    }
}

fn target_tile(view: &RideView) -> (&'static str, String) {
    if !view.controls_trainer {
        return ("TARGET", "--".to_string());
    }
    if let Some(gears) = view
        .gears
        .filter(|_| view.phase == RidePhase::Riding && !view.spiral)
    {
        // The gear's number alone: "12/22" would be too wide for the tile. The mode line
        // says how many there are.
        return ("GEAR", gears.gear.to_string());
    }
    match view.hold {
        Some(TrainerHold::Power(watts)) => (
            if view.ramping {
                "TARGET (RAMPING)"
            } else {
                "TARGET"
            },
            watts.to_string(),
        ),
        Some(TrainerHold::Resistance(percent)) => ("RESISTANCE", format!("{percent}%")),
        None => ("TARGET", "--".to_string()),
    }
}

fn step_tile(workout: Option<&WorkoutProgress>) -> (&'static str, String) {
    match workout {
        None => ("STEP LEFT", "--".to_string()),
        Some(workout) if workout.complete => ("WORKOUT", "Done".to_string()),
        Some(workout) => match workout.step_remaining_seconds {
            Some(left) => ("STEP LEFT", clock(left)),
            None => ("OPEN STEP", clock(workout.step_elapsed_seconds)),
        },
    }
}

fn can_skip(view: &RideView) -> bool {
    view.workout
        .as_ref()
        .is_some_and(|w| !w.complete && (w.steps > 1 || w.step_remaining_seconds.is_none()))
        && matches!(view.phase, RidePhase::Riding | RidePhase::Paused)
}

fn next_line(next: &NextStep) -> String {
    let length = next
        .seconds
        .map_or_else(|| "open-ended step".to_string(), clock);
    match next.watts {
        None => format!("Next: {length} free ride"),
        Some((from, to)) if from == to => format!("Next: {length} at {from} W"),
        Some((from, to)) => format!("Next: {length} ramp from {from} to {to} W"),
    }
}

fn number<T: ToString>(value: Option<T>) -> String {
    value.map_or_else(|| "--".to_string(), |v| v.to_string())
}

fn save_line(save: &SaveStatus) -> String {
    match save {
        SaveStatus::NotYet => "Saving the ride…".to_string(),
        SaveStatus::Saved(path) => format!("Saved to {path}"),
        SaveStatus::NothingRecorded => "Nothing was recorded, so there is no ride file.".into(),
        SaveStatus::Failed(error) => format!("The ride could not be saved: {error}"),
    }
}

#[cfg(test)]
#[path = "ride_tests.rs"]
mod tests;
