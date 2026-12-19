//! Settings screen: rider profile (name, FTP, heart rate, weight), units and theme, the AI
//! features switch and the Claude API key, and the ride's keys with a printable key map.
//!
//! The screen edits a copy of the profile and hands it back on Save; the app decides
//! where to store it.

use egui::{Button, ComboBox, DragValue, RichText, ScrollArea, TextEdit, Ui};

use crate::ai::api::AiError;
use crate::ai::{check_key, Job};
use crate::secrets::Secret;
use crate::storage::config::{Theme, Units, UserProfile};
use crate::storage::ftp_history::FtpChange;
use crate::storage::key_map::key_label;
use crate::storage::settings::{KeySettings, RideKey};
use crate::ui::widgets::{
    accessible_name, error_text, heading, live, primary_button, section, warning_text,
};

/// What the user did on the settings screen this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsAction {
    /// Nothing happened
    None,
    /// Save the edited profile and go back
    Save,
    /// Discard changes and go back
    Cancel,
    /// Write the printable key map and open it
    PrintKeyMap,
    /// Save this Claude API key in the keychain
    SaveKey(Secret),
    /// Remove the Claude API key from the keychain
    RemoveKey,
}

/// A keychain request for the Claude API key, in progress.
#[derive(Debug)]
pub enum KeyJob {
    Check(Job<bool>),
    Save(Job<()>),
    Remove(Job<()>),
}

/// The Claude API key section, shown while the AI features are on.
#[derive(Debug)]
pub struct KeyPanel {
    model: String,
    /// The key as pasted, until it's saved. Never shown: the field hides it.
    pasted: String,
    job: Option<KeyJob>,
    /// What the last request found, and whether it's an error.
    status: Option<(String, bool)>,
}

impl KeyPanel {
    /// The section for `model`, checking whether a key is saved.
    pub fn new(model: &str, check: Job<bool>) -> Self {
        Self {
            model: model.to_string(),
            pasted: String::new(),
            job: Some(KeyJob::Check(check)),
            status: None,
        }
    }

    /// The app started a keychain request.
    pub fn start(&mut self, job: KeyJob) {
        self.job = Some(job);
        self.status = None;
    }

    /// Take the result of the request in progress, if it's in.
    fn poll(&mut self) {
        let status = match &mut self.job {
            None => return,
            Some(KeyJob::Check(job)) => match job.take() {
                None => return,
                Some(Ok(true)) => ok("A key is saved in the keychain."),
                Some(Ok(false)) => ok(
                    "No key saved yet. Make one in the Claude Console (console.anthropic.com, \
                     under API keys), paste it here and save it.",
                ),
                Some(Err(e)) => failed("Couldn't check the keychain", e),
            },
            Some(KeyJob::Save(job)) => match job.take() {
                None => return,
                Some(Ok(())) => {
                    self.pasted.clear();
                    ok("Key saved in the keychain.")
                }
                Some(Err(e)) => failed("The key wasn't saved", e),
            },
            Some(KeyJob::Remove(job)) => match job.take() {
                None => return,
                Some(Ok(())) => ok("Key removed from the keychain."),
                Some(Err(e)) => failed("The key wasn't removed", e),
            },
        };
        self.job = None;
        self.status = Some(status);
    }

    fn show(&mut self, ui: &mut Ui) -> SettingsAction {
        self.poll();
        let mut action = SettingsAction::None;
        section(ui, "Claude API key");
        ui.label(format!(
            "The AI builder and ride debriefs use your own Claude API key, billed to your \
             Claude Console account. The key is kept in the system keychain, never in the data \
             folder. Model: {} (ai.model in settings.toml).",
            self.model
        ));
        ui.add_space(8.0);
        let busy = self.job.is_some();
        ui.horizontal(|ui| {
            accessible_name(
                ui.add(
                    TextEdit::singleline(&mut self.pasted)
                        .password(true)
                        .hint_text("Paste the key: sk-ant-…")
                        .desired_width(320.0),
                ),
                "Claude API key",
            );
            if ui.add_enabled(!busy, Button::new("Save key")).clicked() {
                match check_key(&self.pasted) {
                    Ok(key) => action = SettingsAction::SaveKey(key),
                    Err(why) => self.status = Some((why, true)),
                }
            }
            if ui.add_enabled(!busy, Button::new("Remove key")).clicked() {
                action = SettingsAction::RemoveKey;
            }
        });
        match (&self.job, &self.status) {
            (Some(job), _) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let shown = ui.label(match job {
                        KeyJob::Check(_) => "Checking the keychain…",
                        KeyJob::Save(_) => "Saving the key…",
                        KeyJob::Remove(_) => "Removing the key…",
                    });
                    live(&shown, false);
                });
            }
            (None, Some((text, true))) => {
                live(&ui.label(error_text(ui, text)), false);
            }
            (None, Some((text, false))) => {
                live(&ui.label(text), false);
            }
            (None, None) => {}
        }
        action
    }
}

fn ok(text: &str) -> (String, bool) {
    (text.to_string(), false)
}

fn failed(what: &str, error: AiError) -> (String, bool) {
    let why = match error {
        AiError::Keychain(e) => e.to_string(),
        other => other.to_string(),
    };
    (format!("{what}: {why}."), true)
}

/// Settings screen state.
pub struct SettingsScreen {
    /// Profile as last saved
    original: UserProfile,
    /// Profile being edited
    draft: UserProfile,
    /// Validation message shown under the form
    error: Option<String>,
    /// The ride's keys (set in settings.toml, shown here)
    keys: KeySettings,
    /// What happened to the last key map, set by the app
    pub key_map_status: Option<String>,
    /// The AI features switch, as saved and as edited
    ai_saved: bool,
    ai_enabled: bool,
    /// The Claude API key section, while the AI features are on; set by the app
    pub ai_key: Option<KeyPanel>,
    /// `ftp-history.csv`, newest last, or why it couldn't be read; set by the app
    pub ftp_history: Result<Vec<FtpChange>, String>,
    /// Back or Esc was pressed with unsaved changes: ask before leaving
    confirm_leave: bool,
}

impl SettingsScreen {
    /// Create the screen for the given profile, keys and AI switch.
    pub fn new(profile: UserProfile, keys: KeySettings, ai_enabled: bool) -> Self {
        Self {
            original: profile.clone(),
            draft: profile,
            error: None,
            keys,
            key_map_status: None,
            ai_saved: ai_enabled,
            ai_enabled,
            ai_key: None,
            ftp_history: Ok(Vec::new()),
            confirm_leave: false,
        }
    }

    /// Whether anything on the form differs from what was last saved.
    pub fn has_changes(&self) -> bool {
        let (a, b) = (&self.draft, &self.original);
        self.ai_enabled != self.ai_saved
            || a.name != b.name
            || a.ftp != b.ftp
            || a.max_hr != b.max_hr
            || a.resting_hr != b.resting_hr
            || a.weight_kg != b.weight_kg
            || a.units != b.units
            || a.theme != b.theme
    }

    /// Back or Esc: leave, or ask first if something is unsaved.
    pub fn request_close(&mut self) -> SettingsAction {
        if self.has_changes() {
            self.confirm_leave = true;
            SettingsAction::None
        } else {
            SettingsAction::Cancel
        }
    }

    /// Check the draft and save it, or show why it can't be saved.
    fn try_save(&mut self) -> SettingsAction {
        match self.validate() {
            Ok(()) => SettingsAction::Save,
            Err(message) => {
                self.error = Some(message);
                SettingsAction::None
            }
        }
    }

    /// Whether the edited AI switch is on.
    pub fn ai_enabled(&self) -> bool {
        self.ai_enabled
    }

    /// The edited profile, with zones recalculated from FTP and heart rate.
    pub fn profile(&self) -> UserProfile {
        let mut profile = self.draft.clone();
        // set_ftp only fails outside the range the form allows.
        let _ = profile.set_ftp(self.draft.ftp);
        profile.set_heart_rate(self.draft.max_hr, self.draft.resting_hr);
        profile
    }

    /// Accept the edited profile as the new saved state.
    pub fn mark_saved(&mut self) {
        self.original = self.profile();
        self.draft = self.original.clone();
        self.ai_saved = self.ai_enabled;
        self.error = None;
        self.confirm_leave = false;
    }

    /// Throw away unsaved edits.
    pub fn reset(&mut self) {
        self.draft = self.original.clone();
        self.ai_enabled = self.ai_saved;
        self.error = None;
        self.confirm_leave = false;
    }

    /// Check the draft before saving.
    fn validate(&self) -> Result<(), String> {
        if !UserProfile::validate_ftp(self.draft.ftp) {
            return Err("FTP must be between 50 and 600 W.".to_string());
        }
        if !UserProfile::validate_weight(self.draft.weight_kg) {
            return Err("Weight must be between 30 and 200 kg.".to_string());
        }
        if let (Some(max), Some(rest)) = (self.draft.max_hr, self.draft.resting_hr) {
            if max <= rest {
                return Err("Max heart rate must be above resting heart rate.".to_string());
            }
        }
        Ok(())
    }

    /// Render the screen.
    pub fn show(&mut self, ui: &mut Ui) -> SettingsAction {
        let mut header = SettingsAction::None;
        ui.horizontal(|ui| {
            if ui.button("⬅ Back").clicked() {
                header = self.request_close();
            }
            heading(ui, "Settings");
        });
        ui.add_space(8.0);
        // Esc answers the question if one is showing, as "Keep editing".
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.confirm_leave {
                self.confirm_leave = false;
            } else {
                header = self.request_close();
            }
        }
        // Save and Cancel stay in view under the scrolling settings.
        let bar = ui.spacing().interact_size.y + ui.spacing().item_spacing.y * 3.0 + 1.0;
        let mut action = ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height((ui.available_height() - bar).max(0.0))
            .show(ui, |ui| self.show_contents(ui))
            .inner;
        ui.separator();
        let bar_action = self.save_bar(ui);
        if bar_action != SettingsAction::None {
            action = bar_action;
        }
        if header != SettingsAction::None {
            action = header;
        }
        action
    }

    /// Save and Cancel, the error that stopped a save, and the Esc hint; or, after Back
    /// or Esc with unsaved changes, the question whether to save them.
    fn save_bar(&mut self, ui: &mut Ui) -> SettingsAction {
        let mut action = SettingsAction::None;
        ui.horizontal(|ui| {
            if self.confirm_leave {
                ui.label(warning_text(ui, "Save your changes before leaving?"));
                if ui.add(primary_button(ui, "Save")).clicked() {
                    action = self.try_save();
                }
                if ui.button("Don't save").clicked() {
                    self.reset();
                    action = SettingsAction::Cancel;
                }
                if ui.button("Keep editing").clicked() {
                    self.confirm_leave = false;
                }
                if let Some(error) = &self.error {
                    ui.label(error_text(ui, error));
                }
                return;
            }
            if ui.add(primary_button(ui, "Save")).clicked() {
                action = self.try_save();
            }
            if ui.button("Cancel").clicked() {
                self.reset();
                action = SettingsAction::Cancel;
            }
            if let Some(error) = &self.error {
                ui.label(error_text(ui, error));
            } else {
                ui.label(
                    RichText::new("Esc: back to Home (asks first if anything is unsaved)").weak(),
                );
            }
        });
        action
    }

    fn show_contents(&mut self, ui: &mut Ui) -> SettingsAction {
        let mut action = SettingsAction::None;

        egui::Grid::new("settings_profile")
            .num_columns(2)
            .spacing([24.0, 12.0])
            .show(ui, |ui| {
                let label = ui.label("Name");
                ui.text_edit_singleline(&mut self.draft.name)
                    .labelled_by(label.id);
                ui.end_row();

                let label = ui.label("FTP");
                ui.add(
                    DragValue::new(&mut self.draft.ftp)
                        .range(50..=600)
                        .suffix(" W"),
                )
                .labelled_by(label.id);
                ui.end_row();

                ui.label("Max heart rate");
                optional_bpm(ui, "Max heart rate", &mut self.draft.max_hr, 120..=230, 185);
                ui.end_row();

                ui.label("Resting heart rate");
                optional_bpm(
                    ui,
                    "Resting heart rate",
                    &mut self.draft.resting_hr,
                    30..=100,
                    55,
                );
                ui.end_row();

                let label = ui.label("Weight");
                ui.add(
                    DragValue::new(&mut self.draft.weight_kg)
                        .range(30.0..=200.0)
                        .speed(0.1)
                        .suffix(" kg"),
                )
                .labelled_by(label.id);
                ui.end_row();

                ui.label("Units");
                ComboBox::from_id_salt("settings_units")
                    .selected_text(self.draft.units.to_string())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.draft.units, Units::Metric, "Metric");
                        ui.selectable_value(&mut self.draft.units, Units::Imperial, "Imperial");
                    });
                ui.end_row();

                ui.label("Theme");
                ComboBox::from_id_salt("settings_theme")
                    .selected_text(self.draft.theme.to_string())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.draft.theme, Theme::Dark, "Dark");
                        ui.selectable_value(&mut self.draft.theme, Theme::Light, "Light");
                        ui.selectable_value(
                            &mut self.draft.theme,
                            Theme::System,
                            Theme::System.to_string(),
                        );
                    });
                ui.end_row();

                ui.label("AI features");
                ui.checkbox(
                    &mut self.ai_enabled,
                    "On: Claude writes workouts and debriefs rides",
                );
                ui.end_row();
            });
        ui.label(
            RichText::new(
                "While AI features are off, nothing is sent to Anthropic and no AI controls show.",
            )
            .weak(),
        );
        if self.ai_enabled != self.ai_saved {
            let which = if self.ai_enabled { "on" } else { "off" };
            ui.label(RichText::new(format!("Save to turn the AI features {which}.")).weak());
        }

        if let Some(panel) = &mut self.ai_key {
            ui.add_space(24.0);
            let key_action = panel.show(ui);
            if key_action != SettingsAction::None {
                action = key_action;
            }
        }

        ui.add_space(24.0);
        section(ui, "Ride keys");
        ui.label(
            "Set BikeControl's buttons to send these keys; the Indoor Ride window must be in \
             front. To change them, edit [keys] in settings.toml, then restart the app.",
        );
        // Above the list, so it's on screen without scrolling.
        ui.add_space(8.0);
        if ui.button("Print key map").clicked() {
            action = SettingsAction::PrintKeyMap;
        }
        if let Some(status) = &self.key_map_status {
            live(&ui.label(status), false);
        }
        ui.add_space(8.0);
        // Two keys a row: the list comes in pairs (pause and skip, up and down), and in
        // one column it ran off the bottom of the window.
        egui::Grid::new("settings_keys")
            .num_columns(4)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                for pair in RideKey::ALL.chunks(2) {
                    for &ride_key in pair {
                        ui.label(ride_key.label());
                        ui.label(RichText::new(key_label(self.keys.key(ride_key))).strong());
                    }
                    ui.end_row();
                }
            });

        ui.add_space(24.0);
        self.show_ftp_history(ui);

        action
    }

    /// Each FTP change, newest first, from `ftp-history.csv` in the data folder.
    fn show_ftp_history(&self, ui: &mut Ui) {
        section(ui, "FTP history");
        match &self.ftp_history {
            Err(why) => {
                ui.colored_label(ui.visuals().error_fg_color, why);
            }
            Ok(changes) if changes.is_empty() => {
                ui.label("No FTP changes yet. Each change is kept in ftp-history.csv.");
            }
            Ok(changes) => {
                ui.label("Kept in ftp-history.csv in the data folder.");
                ui.add_space(4.0);
                egui::Grid::new("settings_ftp_history")
                    .num_columns(4)
                    .spacing([24.0, 4.0])
                    .striped(true)
                    .show(ui, |ui| {
                        let mut previous: Option<u16> = None;
                        let rows: Vec<(String, String, String, String)> = changes
                            .iter()
                            .map(|change| {
                                let difference = previous
                                    .map(|p| {
                                        format!("{:+}", i32::from(change.ftp_watts) - i32::from(p))
                                    })
                                    .unwrap_or_default();
                                previous = Some(change.ftp_watts);
                                (
                                    change.date.format("%Y-%m-%d").to_string(),
                                    format!("{} W", change.ftp_watts),
                                    difference,
                                    change.source.clone(),
                                )
                            })
                            .collect();
                        for (date, watts, difference, source) in rows.into_iter().rev() {
                            ui.label(date);
                            ui.label(RichText::new(watts).strong());
                            ui.label(difference);
                            ui.label(RichText::new(source).weak());
                            ui.end_row();
                        }
                    });
            }
        }
    }
}

/// An optional heart-rate field: a checkbox to set it, then a value. `name` is what
/// screen readers call it.
fn optional_bpm(
    ui: &mut Ui,
    name: &str,
    value: &mut Option<u8>,
    range: std::ops::RangeInclusive<u8>,
    default: u8,
) {
    ui.horizontal(|ui| {
        let mut enabled = value.is_some();
        let set = accessible_name(ui.checkbox(&mut enabled, "Set"), format!("Set {name}"));
        if set.changed() {
            *value = enabled.then_some(default);
        }
        if let Some(bpm) = value {
            accessible_name(
                ui.add(DragValue::new(bpm).range(range).suffix(" bpm")),
                name,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ride_keys_and_the_key_map_button_are_shown() {
        let keys = KeySettings {
            shift_up: "F13".to_string(),
            ..KeySettings::default()
        };
        let mut screen = SettingsScreen::new(UserProfile::default(), keys, false);
        screen.key_map_status = Some("Opened key-map.html in the browser.".to_string());
        let text = crate::ui::render_check::painted_text(|ui| {
            screen.show(ui);
        });
        for expected in [
            "Ride keys",
            "Pause / resume",
            "Space",
            "Intensity +5% (heart-rate ride: +5 bpm)",
            "Page Up",
            "Grade up (in gears)",
            "F13",
            "End ride (press twice)",
            "Print key map",
            "Opened key-map.html in the browser.",
        ] {
            assert!(text.iter().any(|t| t == expected), "{expected} in {text:?}");
        }
    }

    #[test]
    fn the_ftp_history_is_shown_newest_first_with_each_change() {
        use chrono::NaiveDate;
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default(), false);
        screen.ftp_history = Ok(vec![
            FtpChange {
                date: day(1),
                ftp_watts: 250,
                source: "settings".to_string(),
            },
            FtpChange {
                date: day(16),
                ftp_watts: 258,
                source: "intervals.icu eFTP".to_string(),
            },
        ]);
        // The section is at the bottom of the page, out of the test's view: draw it alone.
        let text = crate::ui::render_check::painted_text(|ui| {
            screen.show_ftp_history(ui);
        });
        for expected in [
            "FTP history",
            "2026-12-16",
            "258 W",
            "+8",
            "intervals.icu eFTP",
        ] {
            assert!(text.iter().any(|t| t == expected), "{expected} in {text:?}");
        }
        let newest = text.iter().position(|t| t == "258 W").unwrap();
        let oldest = text.iter().position(|t| t == "250 W").unwrap();
        assert!(newest < oldest);
    }

    #[test]
    fn profile_recalculates_power_zones_from_ftp() {
        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default(), false);
        screen.draft.ftp = 300;
        let profile = screen.profile();
        assert_eq!(profile.ftp, 300);
        let expected = crate::metrics::zones::PowerZones::from_ftp(300);
        assert_eq!(
            profile.power_zones.z4_threshold.max_watts,
            expected.z4_threshold.max_watts
        );
    }

    #[test]
    fn validate_rejects_max_hr_below_resting() {
        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default(), false);
        screen.draft.max_hr = Some(60);
        screen.draft.resting_hr = Some(70);
        assert!(screen.validate().is_err());
    }

    #[test]
    fn reset_discards_edits() {
        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default(), false);
        let original_ftp = screen.draft.ftp;
        screen.draft.ftp = original_ftp + 10;
        screen.reset();
        assert_eq!(screen.profile().ftp, original_ftp);
    }

    #[test]
    fn back_leaves_at_once_when_nothing_changed() {
        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default(), false);
        assert!(!screen.has_changes());
        assert_eq!(screen.request_close(), SettingsAction::Cancel);
    }

    #[test]
    fn back_asks_before_dropping_changes() {
        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default(), false);
        screen.draft.ftp += 10;
        assert!(screen.has_changes());
        assert_eq!(screen.request_close(), SettingsAction::None);
        assert!(screen.confirm_leave);
        // "Don't save" resets, and then nothing is unsaved.
        screen.reset();
        assert!(!screen.confirm_leave);
        assert!(!screen.has_changes());
    }

    #[test]
    fn turning_the_ai_switch_counts_as_a_change() {
        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default(), false);
        screen.ai_enabled = true;
        assert!(screen.has_changes());
    }

    #[test]
    fn esc_with_changes_shows_the_question() {
        use crate::ui::render_check::{assert_shows, painted_text};

        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default(), false);
        screen.draft.ftp += 10;
        screen.request_close();
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for label in [
            "Back",
            "Save your changes before leaving?",
            "Don't save",
            "Keep editing",
        ] {
            assert_shows(&texts, label);
        }
    }

    #[test]
    fn form_and_buttons_are_on_screen() {
        use crate::ui::render_check::{assert_shows, painted_text};

        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default(), false);
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for label in ["Back", "FTP", "Weight", "Theme", "Save", "Cancel"] {
            assert_shows(&texts, label);
        }
    }

    #[test]
    fn with_ai_off_there_is_no_key_section() {
        use crate::ui::render_check::{assert_shows, painted_text};

        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default(), false);
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "AI features");
        assert_shows(&texts, "nothing is sent to Anthropic");
        assert!(!texts.iter().any(|t| t.contains("API key")), "{texts:?}");

        screen.ai_enabled = true;
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Save to turn the AI features on.");
        screen.reset();
        assert!(!screen.ai_enabled());
    }

    #[test]
    fn the_key_section_says_what_the_keychain_holds_and_never_shows_the_key() {
        use crate::ui::render_check::{assert_shows, painted_text};

        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default(), true);
        screen.ai_key = Some(KeyPanel::new("claude-haiku-5-5", Job::done(Ok(false))));
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Claude API key");
        assert_shows(&texts, "Model: claude-haiku-5-5");
        assert_shows(&texts, "No key saved yet.");

        let panel = screen.ai_key.as_mut().unwrap();
        panel.pasted = "sk-ant-api03-secret-value".to_string();
        panel.start(KeyJob::Save(Job::done(Err(AiError::Keychain(
            crate::secrets::SecretError::Unavailable,
        )))));
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(
            &texts,
            "The key wasn't saved: this computer has no keychain the app can use.",
        );
        assert!(
            !texts.iter().any(|t| t.contains("secret-value")),
            "the pasted key is hidden: {texts:?}"
        );

        let panel = screen.ai_key.as_mut().unwrap();
        panel.start(KeyJob::Save(Job::done(Ok(()))));
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Key saved in the keychain.");
        assert!(screen.ai_key.as_ref().unwrap().pasted.is_empty());
    }

    #[test]
    fn a_pasted_key_that_isnt_a_claude_key_isnt_saved() {
        let mut panel = KeyPanel::new("claude-haiku-5-5", Job::done(Ok(true)));
        panel.poll();
        assert_eq!(
            panel.status,
            Some(("A key is saved in the keychain.".to_string(), false))
        );
        assert_eq!(check_key("not a key").ok(), None);
    }
}
