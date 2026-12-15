//! Settings screen: rider profile (name, FTP, heart rate, weight), units and theme, and
//! the ride's keys with a printable key map.
//!
//! The screen edits a copy of the profile and hands it back on Save; the app decides
//! where to store it.

use egui::{ComboBox, DragValue, RichText, ScrollArea, Ui};

use crate::storage::config::{Theme, Units, UserProfile};
use crate::storage::key_map::key_label;
use crate::storage::settings::{KeySettings, RideKey};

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
}

impl SettingsScreen {
    /// Create the screen for the given profile.
    pub fn new(profile: UserProfile, keys: KeySettings) -> Self {
        Self {
            original: profile.clone(),
            draft: profile,
            error: None,
            keys,
            key_map_status: None,
        }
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
        self.error = None;
    }

    /// Throw away unsaved edits.
    pub fn reset(&mut self) {
        self.draft = self.original.clone();
        self.error = None;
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
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.show_contents(ui))
            .inner
    }

    fn show_contents(&mut self, ui: &mut Ui) -> SettingsAction {
        let mut action = SettingsAction::None;

        ui.heading("Settings");
        ui.add_space(12.0);

        egui::Grid::new("settings_profile")
            .num_columns(2)
            .spacing([24.0, 12.0])
            .show(ui, |ui| {
                ui.label("Name");
                ui.text_edit_singleline(&mut self.draft.name);
                ui.end_row();

                ui.label("FTP");
                ui.add(
                    DragValue::new(&mut self.draft.ftp)
                        .range(50..=600)
                        .suffix(" W"),
                );
                ui.end_row();

                ui.label("Max heart rate");
                optional_bpm(ui, &mut self.draft.max_hr, 120..=230, 185);
                ui.end_row();

                ui.label("Resting heart rate");
                optional_bpm(ui, &mut self.draft.resting_hr, 30..=100, 55);
                ui.end_row();

                ui.label("Weight");
                ui.add(
                    DragValue::new(&mut self.draft.weight_kg)
                        .range(30.0..=200.0)
                        .speed(0.1)
                        .suffix(" kg"),
                );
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
                    });
                ui.end_row();
            });

        if let Some(error) = &self.error {
            ui.add_space(8.0);
            ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
        }

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if ui.button("Save").clicked() {
                match self.validate() {
                    Ok(()) => action = SettingsAction::Save,
                    Err(message) => self.error = Some(message),
                }
            }
            if ui.button("Cancel").clicked() {
                self.reset();
                action = SettingsAction::Cancel;
            }
        });

        ui.add_space(24.0);
        ui.heading("Ride keys");
        ui.label(
            "Set BikeControl's buttons to send these keys; the Indoor Ride window must be in \
             front. To change them, edit [keys] in settings.toml, then restart the app.",
        );
        ui.add_space(8.0);
        egui::Grid::new("settings_keys")
            .num_columns(2)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                for ride_key in RideKey::ALL {
                    ui.label(ride_key.label());
                    ui.label(RichText::new(key_label(self.keys.key(ride_key))).strong());
                    ui.end_row();
                }
            });
        ui.add_space(8.0);
        if ui.button("Print key map").clicked() {
            action = SettingsAction::PrintKeyMap;
        }
        if let Some(status) = &self.key_map_status {
            ui.label(status);
        }

        action
    }
}

/// An optional heart-rate field: a checkbox to set it, then a value.
fn optional_bpm(
    ui: &mut Ui,
    value: &mut Option<u8>,
    range: std::ops::RangeInclusive<u8>,
    default: u8,
) {
    ui.horizontal(|ui| {
        let mut enabled = value.is_some();
        if ui.checkbox(&mut enabled, "").changed() {
            *value = enabled.then_some(default);
        }
        if let Some(bpm) = value {
            ui.add(DragValue::new(bpm).range(range).suffix(" bpm"));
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
        let mut screen = SettingsScreen::new(UserProfile::default(), keys);
        screen.key_map_status = Some("Opened key-map.html in the browser.".to_string());
        let text = crate::ui::render_check::painted_text(|ui| {
            screen.show(ui);
        });
        for expected in [
            "Ride keys",
            "Pause / resume",
            "Space",
            "Intensity +5%",
            "Page Up",
            "F13",
            "End ride (press twice)",
            "Print key map",
            "Opened key-map.html in the browser.",
        ] {
            assert!(text.iter().any(|t| t == expected), "{expected} in {text:?}");
        }
    }

    #[test]
    fn profile_recalculates_power_zones_from_ftp() {
        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default());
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
        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default());
        screen.draft.max_hr = Some(60);
        screen.draft.resting_hr = Some(70);
        assert!(screen.validate().is_err());
    }

    #[test]
    fn reset_discards_edits() {
        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default());
        let original_ftp = screen.draft.ftp;
        screen.draft.ftp = original_ftp + 10;
        screen.reset();
        assert_eq!(screen.profile().ftp, original_ftp);
    }

    #[test]
    fn form_and_buttons_are_on_screen() {
        use crate::ui::render_check::{assert_shows, painted_text};

        let mut screen = SettingsScreen::new(UserProfile::default(), KeySettings::default());
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for label in ["FTP", "Weight", "Theme", "Save", "Cancel"] {
            assert_shows(&texts, label);
        }
    }
}
