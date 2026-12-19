//! UI module for egui-based user interface.

pub mod chart;
pub mod format;
pub mod keys;
pub mod screens;
pub mod theme;
pub mod upload_status;

pub use theme::Theme;

/// Draw a screen without a window, to check what it shows.
#[cfg(test)]
pub(crate) mod render_check {
    use egui::{Context, FontId, Pos2, RawInput, Rect, Shape, Vec2};

    /// Run `show` in a 1280×800 window (the app's default size) and return every piece
    /// of text that was painted. egui skips painting widgets outside the window, so text
    /// pushed off-screen by a layout mistake is missing from the result.
    ///
    /// Panics if any painted text uses a character the default fonts can't draw (it
    /// would show as an empty box).
    pub fn painted_text(mut show: impl FnMut(&mut egui::Ui)) -> Vec<String> {
        let ctx = Context::default();
        // Lay out with the app's own fonts, type scale and spacing, so text pushed
        // off-screen by bigger type shows up here.
        crate::ui::theme::install_fonts(&ctx);
        crate::ui::theme::Theme::Dark.apply(&ctx);
        let input = || RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
            ..Default::default()
        };
        let mut frame = |ctx: &Context| {
            egui::CentralPanel::default().show(ctx, |ui| show(ui));
        };
        // Some widgets (grids) only measure themselves on the first frame.
        let _ = ctx.run(input(), &mut frame);
        let output = ctx.run(input(), &mut frame);

        let mut texts = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut texts);
        }
        for text in &texts {
            // Line breaks in multi-line text aren't drawn.
            let drawn = text.replace('\n', "");
            let drawable =
                ctx.fonts_mut(|fonts| fonts.has_glyphs(&FontId::proportional(14.0), &drawn));
            assert!(drawable, "the default fonts can't draw {text:?}");
        }
        texts
    }

    fn collect(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Text(text) => out.push(text.galley.text().to_string()),
            Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }

    /// Assert that some painted text contains `needle`.
    pub fn assert_shows(texts: &[String], needle: &str) {
        assert!(
            texts.iter().any(|t| t.contains(needle)),
            "{needle:?} is not on screen; painted: {texts:?}"
        );
    }
}
