//! Small building blocks the screens share, so the same role looks the same everywhere.
//! They only build what egui paints; each screen keeps its own click handling.

use egui::{Button, RichText, Ui, WidgetText};

use crate::ui::theme;

/// The one main action on a screen: accent fill with white text.
pub fn primary_button(ui: &Ui, text: impl Into<RichText>) -> Button<'static> {
    let visuals = ui.visuals();
    Button::new(text.into().color(theme::ON_PRIMARY)).fill(theme::primary_fill(visuals))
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

/// Screen readers read `name` for `response`: for widgets with no visible label of their
/// own, such as a chart or a bare checkbox.
pub fn accessible_name(response: egui::Response, name: impl Into<String>) -> egui::Response {
    let name = name.into();
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_label(name);
    });
    response
}

/// A section title that screen readers treat as a heading.
pub fn section(ui: &mut Ui, text: impl Into<String>) -> egui::Response {
    let response = ui.label(section_title(text));
    heading_role(&response);
    response
}

/// A screen or section heading that screen readers also treat as one.
pub fn heading(ui: &mut Ui, text: impl Into<RichText>) -> egui::Response {
    let response = ui.heading(text);
    heading_role(&response);
    response
}

/// Screen readers treat `response` (a title label) as a heading.
pub fn heading_role(response: &egui::Response) {
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
    });
}

/// Screen readers announce `response`'s text when it changes. `urgent` interrupts
/// whatever is being read (for a lost connection); otherwise it waits its turn.
pub fn live(response: &egui::Response, urgent: bool) {
    use egui::accesskit::Live;
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_live(if urgent {
            Live::Assertive
        } else {
            Live::Polite
        });
    });
}

/// `text` cut to at most `max_chars` characters by replacing its middle with "…", so a
/// path keeps its root and its last folder.
pub fn shorten_middle(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_owned();
    }
    if max_chars == 0 {
        return String::new();
    }
    let kept = max_chars - 1;
    let tail = kept.div_ceil(2);
    let head = kept - tail;
    let mut out: String = chars[..head].iter().collect();
    out.push('…');
    out.extend(&chars[chars.len() - tail..]);
    out
}

/// A one-line label that shortens `text` in the middle to fit the space left, with the
/// whole text on hover when it was shortened.
pub fn middle_label(ui: &mut Ui, text: &str) -> egui::Response {
    let width = ui.available_width();
    let fits = |candidate: &str| {
        WidgetText::from(candidate)
            .into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Body,
            )
            .size()
            .x
            <= width
    };
    let total = text.chars().count();
    let mut shown = text.to_owned();
    if !fits(&shown) {
        // The longest shortened text that fits.
        let (mut low, mut high) = (0, total);
        while low < high {
            let mid = (low + high).div_ceil(2);
            if fits(&shorten_middle(text, mid)) {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        shown = shorten_middle(text, low);
    }
    let response = ui.add(egui::Label::new(shown.as_str()).wrap_mode(egui::TextWrapMode::Extend));
    if shown != text {
        accessible_name(response, text).on_hover_text(text)
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shorten_middle_keeps_both_ends() {
        use super::shorten_middle;
        assert_eq!(
            shorten_middle("/Users/rider/Indoor Ride", 40),
            "/Users/rider/Indoor Ride"
        );
        assert_eq!(
            shorten_middle("/Users/rider/Documents/Indoor Ride", 13),
            "/Users…r Ride"
        );
        assert_eq!(shorten_middle("abcdef", 13).chars().count(), 6);
        assert_eq!(shorten_middle("abcdef", 4), "a…ef");
        assert_eq!(shorten_middle("abcdef", 1), "…");
        assert_eq!(shorten_middle("abcdef", 0), "");
    }

    use super::*;
    use egui::accesskit::{Live, Role};
    use egui::{Context, RawInput};

    /// Run one frame with a screen reader attached and return the tree egui sends it.
    fn tree(mut show: impl FnMut(&mut Ui)) -> egui::accesskit::TreeUpdate {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let output = ctx.run(RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show(ui));
        });
        output
            .platform_output
            .accesskit_update
            .expect("accesskit is on")
    }

    #[test]
    fn helpers_reach_the_screen_reader() {
        let mut text = String::new();
        let mut ids = None;
        let update = tree(|ui| {
            let label = ui.label("Name");
            let field = ui.text_edit_singleline(&mut text).labelled_by(label.id);
            let title = ui.heading("Settings");
            heading_role(&title);
            let status = ui.label("Connected");
            live(&status, false);
            let chart = ui.allocate_response(egui::vec2(10.0, 10.0), egui::Sense::hover());
            let chart = accessible_name(chart, "Workout chart");
            ids = Some((label.id, field.id, title.id, status.id, chart.id));
        });
        let (label, field, title, status, chart) = ids.unwrap();
        let node = |id: egui::Id| {
            update
                .nodes
                .iter()
                .find(|(node_id, _)| *node_id == egui::accesskit::NodeId(id.value()))
                .map(|(_, node)| node.clone())
                .expect("node in tree")
        };
        assert_eq!(
            node(field).labelled_by(),
            [egui::accesskit::NodeId(label.value())]
        );
        assert_eq!(node(title).role(), Role::Heading);
        assert_eq!(node(status).live(), Some(Live::Polite));
        assert_eq!(node(chart).label(), Some("Workout chart"));
    }
}
