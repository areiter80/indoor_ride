//! First start: choose the data folder, where settings, workouts and rides are kept.

use std::path::PathBuf;

use crate::ui::widgets::{error_text, heading};
use egui::Ui;

/// What the rider asked for this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataFolderAction {
    None,
    /// Use (and create if needed) this folder.
    Use(PathBuf),
}

/// Data folder screen state.
#[derive(Debug)]
pub struct DataFolderScreen {
    /// The folder being typed.
    pub path: String,
    /// Why the last choice didn't work.
    pub error: Option<String>,
}

impl DataFolderScreen {
    /// Start with `suggested` in the box.
    pub fn new(suggested: PathBuf) -> Self {
        Self {
            path: suggested.display().to_string(),
            error: None,
        }
    }

    /// Render the screen.
    pub fn show(&mut self, ui: &mut Ui) -> DataFolderAction {
        let mut action = DataFolderAction::None;
        heading(ui, "Choose the data folder");
        ui.add_space(8.0);
        ui.label(
            "Indoor Ride keeps its settings (settings.toml), your workouts (workouts/) and \
             your rides (rides/) as plain files in one folder. Choose where it goes; a \
             folder you sync (iCloud Drive, Dropbox) works too. It is created if it doesn't \
             exist, and nothing in it is deleted.",
        );
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let label = ui.label("Folder:");
            ui.add(egui::TextEdit::singleline(&mut self.path).desired_width(560.0))
                .labelled_by(label.id);
        });
        ui.add_space(8.0);
        let path = self.path.trim();
        if ui
            .add_enabled(!path.is_empty(), egui::Button::new("Use this folder"))
            .clicked()
        {
            action = DataFolderAction::Use(PathBuf::from(path));
        }
        if let Some(error) = &self.error {
            ui.add_space(8.0);
            ui.label(error_text(ui, error));
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::render_check::{assert_shows, painted_text};

    #[test]
    fn it_explains_the_folder_and_shows_the_suggestion_and_errors() {
        let mut screen = DataFolderScreen::new(PathBuf::from("/Users/me/Documents/Indoor Ride"));
        screen.error = Some("Could not create /nope: permission denied".into());
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Choose the data folder");
        assert_shows(&texts, "/Users/me/Documents/Indoor Ride");
        assert_shows(&texts, "Use this folder");
        assert_shows(&texts, "permission denied");
    }
}
