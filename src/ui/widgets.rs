//! Small building blocks the screens share, so the same role looks the same everywhere.
//! They only build what egui paints; each screen keeps its own click handling.

use egui::{Button, RichText, Ui, WidgetText};

use crate::ui::theme;

/// The one main action on a screen: accent fill with white text.
pub fn primary_button(ui: &Ui, text: impl Into<String>) -> Button<'static> {
    let visuals = ui.visuals();
    Button::new(RichText::new(text).color(theme::ON_PRIMARY)).fill(theme::primary_fill(visuals))
}

/// Text that says something failed or can't be done.
pub fn error_text(ui: &Ui, text: impl Into<String>) -> RichText {
    RichText::new(text).color(ui.visuals().error_fg_color)
}

/// Text that asks for care: unsaved changes, steps above the steady max.
pub fn warning_text(ui: &Ui, text: impl Into<String>) -> RichText {
    RichText::new(text).color(ui.visuals().warn_fg_color)
}

/// Text that says something worked or is connected.
pub fn success_text(ui: &Ui, text: impl Into<String>) -> RichText {
    RichText::new(text).color(theme::success_color(ui.visuals()))
}

/// The title of a group of controls within a screen.
pub fn section_title(text: impl Into<String>) -> WidgetText {
    RichText::new(text)
        .size(theme::type_scale::SECTION)
        .strong()
        .into()
}
