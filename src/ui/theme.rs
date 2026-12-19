//! UI theme definitions.
//!
//! T052: Implement dark theme colors
//! T061: Integrate dark-light crate for system theme detection
//! T062: Implement ThemePreference enum handling
//! T063: Add system theme polling
//! T064: Implement smooth theme transition

use egui::{Color32, Visuals};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Theme configuration for the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

impl From<crate::storage::config::Theme> for Theme {
    fn from(theme: crate::storage::config::Theme) -> Self {
        match theme {
            crate::storage::config::Theme::Dark => Theme::Dark,
            crate::storage::config::Theme::Light => Theme::Light,
        }
    }
}

impl Theme {
    /// Get the egui Visuals for this theme.
    pub fn visuals(&self) -> Visuals {
        match self {
            Theme::Dark => dark_visuals(),
            Theme::Light => light_visuals(),
        }
    }

    /// The whole egui style for this theme: colours, type scale and spacing.
    pub fn style(&self) -> egui::Style {
        let mut style = egui::Style {
            visuals: self.visuals(),
            ..Default::default()
        };
        style.text_styles = text_styles();
        let spacing = &mut style.spacing;
        spacing.interact_size.y = CONTROL_HEIGHT;
        spacing.button_padding = egui::vec2(10.0, 4.0);
        spacing.item_spacing = egui::vec2(8.0, 6.0);
        style
    }

    /// Apply this theme's style to `ctx`. Fonts are installed separately, once, with
    /// [`install_fonts`].
    pub fn apply(&self, ctx: &egui::Context) {
        ctx.set_style(self.style());
    }
}

// ---------------------------------------------------------------------------
// Type and spacing
// ---------------------------------------------------------------------------

/// Height of buttons and other controls, in points (macOS's minimum is 20).
pub const CONTROL_HEIGHT: f32 = 26.0;

/// Margin around the content of the main panel, in points.
pub const PANEL_MARGIN: i8 = 16;

/// Spacing scale for `ui.add_space`: every gap is one of these.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
    pub const XXXL: f32 = 40.0;
}

/// Name of the text style for section titles inside a screen (18 pt).
pub const SECTION_TITLE: &str = "SectionTitle";
/// Name of the text style for the app title on Home (32 pt).
pub const DISPLAY_TITLE: &str = "DisplayTitle";

/// The text style for section titles inside a screen.
pub fn section_title_style() -> egui::TextStyle {
    egui::TextStyle::Name(SECTION_TITLE.into())
}

/// The text style for the app title on Home.
pub fn display_title_style() -> egui::TextStyle {
    egui::TextStyle::Name(DISPLAY_TITLE.into())
}

/// Font family for the ride screen's big numbers: Atkinson Hyperlegible Mono, 600.
pub const NUMBERS_FAMILY: &str = "NumbersSemiBold";

/// The font family for the ride screen's big numbers.
pub fn numbers_family() -> egui::FontFamily {
    egui::FontFamily::Name(NUMBERS_FAMILY.into())
}

/// egui's original proportional fonts, still used by the ride screen until its own
/// type step (plan step 3.5).
pub const CLASSIC_FAMILY: &str = "Classic";
/// egui's original monospace fonts, for the same screens.
pub const CLASSIC_MONO_FAMILY: &str = "ClassicMono";

/// egui's default type scale in egui's original fonts: the ride screen fits its text to
/// the window with these metrics.
pub fn classic_text_styles() -> std::collections::BTreeMap<egui::TextStyle, egui::FontId> {
    egui::Style::default()
        .text_styles
        .into_iter()
        .map(|(style, font)| {
            let family = match font.family {
                egui::FontFamily::Monospace => egui::FontFamily::Name(CLASSIC_MONO_FAMILY.into()),
                _ => egui::FontFamily::Name(CLASSIC_FAMILY.into()),
            };
            (style, egui::FontId::new(font.size, family))
        })
        .collect()
}

fn text_styles() -> std::collections::BTreeMap<egui::TextStyle, egui::FontId> {
    use egui::{FontFamily, FontId, TextStyle};
    [
        (
            TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(15.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(15.0, FontFamily::Monospace),
        ),
        (
            TextStyle::Heading,
            FontId::new(24.0, FontFamily::Proportional),
        ),
        (
            section_title_style(),
            FontId::new(18.0, FontFamily::Proportional),
        ),
        (
            display_title_style(),
            FontId::new(32.0, FontFamily::Proportional),
        ),
    ]
    .into()
}

const TEXT_FONT: &str = "AtkinsonHyperlegibleNext-Regular";
const MONO_FONT: &str = "AtkinsonHyperlegibleMono-Regular";
const MONO_SEMIBOLD_FONT: &str = "AtkinsonHyperlegibleMono-SemiBold";

/// The bundled fonts, with egui's own fonts kept behind them for symbols they lack
/// (such as ✓ and ⚠).
pub fn font_definitions() -> egui::FontDefinitions {
    use egui::{FontData, FontFamily};
    use std::sync::Arc;

    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        (
            TEXT_FONT,
            &include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf")[..],
        ),
        (
            MONO_FONT,
            &include_bytes!("../../assets/fonts/AtkinsonHyperlegibleMono-Regular.ttf")[..],
        ),
        (
            MONO_SEMIBOLD_FONT,
            &include_bytes!("../../assets/fonts/AtkinsonHyperlegibleMono-SemiBold.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }

    let fallbacks = |family: &FontFamily, fonts: &egui::FontDefinitions| {
        fonts.families.get(family).cloned().unwrap_or_default()
    };
    let proportional = fallbacks(&FontFamily::Proportional, &fonts);
    let monospace = fallbacks(&FontFamily::Monospace, &fonts);

    let with_first = |first: &str, rest: &[String]| {
        std::iter::once(first.to_owned())
            .chain(rest.iter().cloned())
            .collect::<Vec<_>>()
    };
    fonts.families.insert(
        FontFamily::Name(CLASSIC_FAMILY.into()),
        proportional.clone(),
    );
    fonts.families.insert(
        FontFamily::Name(CLASSIC_MONO_FAMILY.into()),
        monospace.clone(),
    );
    fonts.families.insert(
        FontFamily::Proportional,
        with_first(TEXT_FONT, &proportional),
    );
    fonts
        .families
        .insert(FontFamily::Monospace, with_first(MONO_FONT, &monospace));
    fonts
        .families
        .insert(numbers_family(), with_first(MONO_SEMIBOLD_FONT, &monospace));
    fonts
}

/// Install the bundled fonts in `ctx`. Call once, when the app starts.
pub fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions());
}

/// The main panel's frame: the theme's panel fill with the standard margin.
pub fn central_panel_frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::central_panel(style).inner_margin(PANEL_MARGIN)
}

/// T061: Detect the current system theme using dark-light crate.
pub fn detect_system_theme() -> Theme {
    match dark_light::detect() {
        dark_light::Mode::Dark => Theme::Dark,
        dark_light::Mode::Light => Theme::Light,
        dark_light::Mode::Default => Theme::Dark, // Default to dark if unknown
    }
}

/// T063: System theme monitor for polling and change detection.
pub struct ThemeMonitor {
    /// Current detected system theme
    current_system_theme: Theme,
    /// Last time we checked the system theme
    last_check: Instant,
    /// Polling interval (default: 5 seconds as per spec)
    poll_interval: Duration,
    /// Whether a theme change is in progress (for animation)
    transitioning: Arc<AtomicBool>,
    /// Transition progress (0.0 to 1.0)
    transition_progress: f32,
    /// Theme we're transitioning from
    transition_from: Option<Theme>,
    /// Theme we're transitioning to
    transition_to: Option<Theme>,
}

impl Default for ThemeMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl ThemeMonitor {
    /// Create a new theme monitor with default settings.
    pub fn new() -> Self {
        Self {
            current_system_theme: detect_system_theme(),
            last_check: Instant::now(),
            poll_interval: Duration::from_secs(5),
            transitioning: Arc::new(AtomicBool::new(false)),
            transition_progress: 1.0,
            transition_from: None,
            transition_to: None,
        }
    }

    /// Create a theme monitor with a custom polling interval.
    pub fn with_poll_interval(interval: Duration) -> Self {
        Self {
            poll_interval: interval,
            ..Self::new()
        }
    }

    /// Poll for system theme changes.
    ///
    /// Returns Some(Theme) if the theme changed, None otherwise.
    pub fn poll(&mut self) -> Option<Theme> {
        let now = Instant::now();
        if now.duration_since(self.last_check) >= self.poll_interval {
            self.last_check = now;

            let new_theme = detect_system_theme();
            if new_theme != self.current_system_theme {
                let old_theme = self.current_system_theme;
                self.current_system_theme = new_theme;

                // Start transition animation
                self.start_transition(old_theme, new_theme);

                return Some(new_theme);
            }
        }
        None
    }

    /// Get the current system theme.
    pub fn current_theme(&self) -> Theme {
        self.current_system_theme
    }

    /// T064: Start a smooth theme transition.
    fn start_transition(&mut self, from: Theme, to: Theme) {
        self.transitioning.store(true, Ordering::SeqCst);
        self.transition_from = Some(from);
        self.transition_to = Some(to);
        self.transition_progress = 0.0;
    }

    /// T064: Update the transition animation.
    ///
    /// Call this each frame during a transition.
    /// Returns the current effective theme (may be transitioning).
    pub fn update_transition(&mut self, delta_seconds: f32) -> Theme {
        if !self.transitioning.load(Ordering::SeqCst) {
            return self.current_system_theme;
        }

        // Transition speed: complete in ~0.3 seconds
        let speed = 3.0;
        self.transition_progress += delta_seconds * speed;

        if self.transition_progress >= 1.0 {
            self.transition_progress = 1.0;
            self.transitioning.store(false, Ordering::SeqCst);
            self.transition_from = None;

            if let Some(to) = self.transition_to.take() {
                return to;
            }
        }

        // During transition, return target theme (egui handles blending)
        self.transition_to.unwrap_or(self.current_system_theme)
    }

    /// Check if a theme transition is in progress.
    pub fn is_transitioning(&self) -> bool {
        self.transitioning.load(Ordering::SeqCst)
    }

    /// Get the transition progress (0.0 to 1.0).
    pub fn transition_progress(&self) -> f32 {
        self.transition_progress
    }

    /// Force a theme check immediately.
    pub fn check_now(&mut self) -> Theme {
        self.last_check = Instant::now();
        self.current_system_theme = detect_system_theme();
        self.current_system_theme
    }
}

/// T064: Blend two visuals for smooth theme transition.
///
/// Note: This is a simplified implementation that doesn't interpolate
/// all visual properties. For a fully smooth transition, consider
/// using egui's built-in animation capabilities.
pub fn blend_visuals(from: &Visuals, to: &Visuals, t: f32) -> Visuals {
    if t <= 0.0 {
        return from.clone();
    }
    if t >= 1.0 {
        return to.clone();
    }

    // For now, snap to target after halfway point
    // A more sophisticated implementation would interpolate colors
    if t >= 0.5 {
        to.clone()
    } else {
        from.clone()
    }
}

/// T064: Interpolate between two colors.
#[allow(dead_code)]
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv_t = 1.0 - t;

    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv_t + b.r() as f32 * t) as u8,
        (a.g() as f32 * inv_t + b.g() as f32 * t) as u8,
        (a.b() as f32 * inv_t + b.b() as f32 * t) as u8,
        (a.a() as f32 * inv_t + b.a() as f32 * t) as u8,
    )
}

/// Dark theme colors.
pub struct DarkTheme;

impl DarkTheme {
    /// Background color
    pub const BACKGROUND: Color32 = Color32::from_rgb(18, 18, 24);
    /// Panel background
    pub const PANEL_BG: Color32 = Color32::from_rgb(28, 28, 36);
    /// Card background
    pub const CARD_BG: Color32 = Color32::from_rgb(38, 38, 48);
    /// Primary text
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(240, 240, 245);
    /// Secondary text
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(160, 160, 170);
    /// Muted text (6.1:1 on the panel)
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x9A, 0x9A, 0xA6);
    /// Accent color (blue)
    pub const ACCENT: Color32 = Color32::from_rgb(66, 133, 244);
    /// Success color (green, 7.6:1 on the panel)
    pub const SUCCESS: Color32 = Color32::from_rgb(0x4C, 0xC3, 0x8A);
    /// Warning color (yellow, 9.9:1 on the panel)
    pub const WARNING: Color32 = Color32::from_rgb(0xFB, 0xBC, 0x04);
    /// Error color (red, 6.1:1 on the panel)
    pub const ERROR: Color32 = Color32::from_rgb(0xF2, 0x76, 0x6B);
    /// Border of inputs and other controls (at least 3:1 on the panel)
    pub const BORDER: Color32 = Color32::from_rgb(110, 110, 122);
    /// Hovered control fill
    pub const HOVER_BG: Color32 = Color32::from_rgb(50, 50, 62);
}

/// Light theme colors.
pub struct LightTheme;

impl LightTheme {
    /// Background color
    pub const BACKGROUND: Color32 = Color32::from_rgb(250, 250, 252);
    /// Panel background
    pub const PANEL_BG: Color32 = Color32::from_rgb(255, 255, 255);
    /// Card background
    pub const CARD_BG: Color32 = Color32::from_rgb(245, 245, 248);
    /// Primary text
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(32, 32, 40);
    /// Secondary text
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(96, 96, 104);
    /// Muted text (5.3:1 on the panel)
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x6B, 0x6B, 0x76);
    /// Accent color (blue)
    pub const ACCENT: Color32 = Color32::from_rgb(26, 115, 232);
    /// Success color (green, 5.1:1 on the panel)
    pub const SUCCESS: Color32 = Color32::from_rgb(0x1B, 0x7F, 0x3B);
    /// Warning color (amber, 5.9:1 on the panel)
    pub const WARNING: Color32 = Color32::from_rgb(0x8A, 0x5A, 0x00);
    /// Error color (red, 6.5:1 on the panel)
    pub const ERROR: Color32 = Color32::from_rgb(0xB3, 0x26, 0x1E);
    /// Border of inputs and other controls (at least 3:1 on the panel)
    pub const BORDER: Color32 = Color32::from_rgb(118, 118, 126);
    /// Hovered control fill
    pub const HOVER_BG: Color32 = Color32::from_rgb(230, 230, 235);
    /// Pressed control fill: a pale accent, so bold text (drawn in the pressed text
    /// colour) stays readable on the panel too
    pub const ACTIVE_BG: Color32 = Color32::from_rgb(210, 227, 252);
}

/// The colours one theme is built from.
struct Palette {
    background: Color32,
    panel: Color32,
    card: Color32,
    hover: Color32,
    pressed: Color32,
    text: Color32,
    text_secondary: Color32,
    accent: Color32,
    selection_alpha: f32,
    border: Color32,
    status: StatusColors,
}

/// Colours for status text, each at 4.5:1 or better on the panel of its theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusColors {
    pub error: Color32,
    pub warning: Color32,
    pub success: Color32,
    /// Secondary text: hints, units, file paths.
    pub muted: Color32,
}

const DARK_STATUS: StatusColors = StatusColors {
    error: DarkTheme::ERROR,
    warning: DarkTheme::WARNING,
    success: DarkTheme::SUCCESS,
    muted: DarkTheme::TEXT_MUTED,
};

const LIGHT_STATUS: StatusColors = StatusColors {
    error: LightTheme::ERROR,
    warning: LightTheme::WARNING,
    success: LightTheme::SUCCESS,
    muted: LightTheme::TEXT_MUTED,
};

/// The status colours for the theme `visuals` belong to.
pub fn status(visuals: &Visuals) -> StatusColors {
    if visuals.dark_mode {
        DARK_STATUS
    } else {
        LIGHT_STATUS
    }
}

/// How much a disabled widget's colours are faded: enough to look unavailable while its
/// text stays at about 3:1 on the panel.
const DISABLED_ALPHA: f32 = 0.7;

/// Width of the focus ring and of the pressed-widget outline.
const FOCUS_STROKE_WIDTH: f32 = 2.0;

fn themed_visuals(mut visuals: Visuals, p: &Palette) -> Visuals {
    visuals.window_fill = p.panel;
    visuals.panel_fill = p.panel;
    visuals.faint_bg_color = p.card;
    visuals.extreme_bg_color = p.background;

    // egui 0.33 buttons paint `weak_bg_fill`; inputs and checkboxes paint `bg_fill`.
    visuals.widgets.noninteractive.bg_fill = p.card;
    for (widget, fill) in [
        (&mut visuals.widgets.inactive, p.card),
        (&mut visuals.widgets.hovered, p.hover),
        (&mut visuals.widgets.active, p.pressed),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
    }

    visuals.selection.bg_fill = p.accent.linear_multiply(p.selection_alpha);
    visuals.selection.stroke.color = p.accent;
    visuals.selection.stroke.width = FOCUS_STROKE_WIDTH;

    visuals.widgets.noninteractive.fg_stroke.color = p.text;
    visuals.widgets.inactive.fg_stroke.color = p.text_secondary;
    visuals.widgets.hovered.fg_stroke.color = p.text;
    visuals.widgets.active.fg_stroke.color = p.text;

    // Inputs and checkboxes get a visible edge (egui's default width is 0).
    visuals.widgets.noninteractive.bg_stroke.color = p.border;
    visuals.widgets.inactive.bg_stroke.color = p.border;
    visuals.widgets.inactive.bg_stroke.width = 1.0;
    visuals.widgets.active.bg_stroke.width = FOCUS_STROKE_WIDTH;

    visuals.error_fg_color = p.status.error;
    visuals.warn_fg_color = p.status.warning;
    visuals.weak_text_color = Some(p.status.muted);
    visuals.disabled_alpha = DISABLED_ALPHA;

    visuals
}

/// Create dark theme visuals.
fn dark_visuals() -> Visuals {
    themed_visuals(
        Visuals::dark(),
        &Palette {
            background: DarkTheme::BACKGROUND,
            panel: DarkTheme::PANEL_BG,
            card: DarkTheme::CARD_BG,
            hover: DarkTheme::HOVER_BG,
            pressed: DarkTheme::ACCENT,
            text: DarkTheme::TEXT_PRIMARY,
            text_secondary: DarkTheme::TEXT_SECONDARY,
            accent: DarkTheme::ACCENT,
            selection_alpha: 0.4,
            border: DarkTheme::BORDER,
            status: DARK_STATUS,
        },
    )
}

/// Create light theme visuals.
fn light_visuals() -> Visuals {
    themed_visuals(
        Visuals::light(),
        &Palette {
            background: LightTheme::BACKGROUND,
            panel: LightTheme::PANEL_BG,
            card: LightTheme::CARD_BG,
            hover: LightTheme::HOVER_BG,
            pressed: LightTheme::ACTIVE_BG,
            text: LightTheme::TEXT_PRIMARY,
            text_secondary: LightTheme::TEXT_SECONDARY,
            accent: LightTheme::ACCENT,
            selection_alpha: 0.2,
            border: LightTheme::BORDER,
            status: LIGHT_STATUS,
        },
    )
}

/// Power zone colors for display.
pub mod zone_colors {
    use egui::Color32;

    /// Default zone colors (normal color vision).
    pub const Z1_RECOVERY: Color32 = Color32::from_rgb(128, 128, 128);
    pub const Z2_ENDURANCE: Color32 = Color32::from_rgb(0, 128, 255);
    pub const Z3_TEMPO: Color32 = Color32::from_rgb(0, 200, 100);
    pub const Z4_THRESHOLD: Color32 = Color32::from_rgb(255, 200, 0);
    pub const Z5_VO2MAX: Color32 = Color32::from_rgb(255, 128, 0);
    pub const Z6_ANAEROBIC: Color32 = Color32::from_rgb(255, 50, 50);
    pub const Z7_NEUROMUSCULAR: Color32 = Color32::from_rgb(180, 0, 180);

    /// Ride screen backgrounds for zones 1 to 7 (index 0 is zone 1): the same hue
    /// families as the chart fills above, each dark enough for white numbers.
    pub const ZONE_BACKGROUNDS: [Color32; 7] = [
        Color32::from_rgb(0x4a, 0x4f, 0x57),
        Color32::from_rgb(0x1f, 0x4e, 0x8c),
        Color32::from_rgb(0x1e, 0x6b, 0x3a),
        Color32::from_rgb(0x8a, 0x6d, 0x00),
        Color32::from_rgb(0xa0, 0x46, 0x1a),
        Color32::from_rgb(0x9b, 0x1c, 0x1c),
        Color32::from_rgb(0x5b, 0x2a, 0x86),
    ];

    /// Get the color for a power zone (1-7) using the default palette.
    pub fn power_zone_color(zone: u8) -> Color32 {
        match zone {
            1 => Z1_RECOVERY,
            2 => Z2_ENDURANCE,
            3 => Z3_TEMPO,
            4 => Z4_THRESHOLD,
            5 => Z5_VO2MAX,
            6 => Z6_ANAEROBIC,
            7 => Z7_NEUROMUSCULAR,
            _ => Color32::GRAY,
        }
    }

    /// Get the color for a HR zone (1-5) using the default palette.
    pub fn hr_zone_color(zone: u8) -> Color32 {
        match zone {
            1 => Z1_RECOVERY,
            2 => Z2_ENDURANCE,
            3 => Z3_TEMPO,
            4 => Z4_THRESHOLD,
            5 => Z6_ANAEROBIC, // Red for max effort
            _ => Color32::GRAY,
        }
    }
}

/// Colours of the ride screen, which is always drawn dark on a zone background.
pub mod ride_colors {
    use egui::Color32;

    /// Background while paused, not in ERG, or with no target.
    pub const NEUTRAL: Color32 = Color32::from_rgb(0x2b, 0x2f, 0x36);
    /// Numbers and labels.
    pub const TEXT: Color32 = Color32::WHITE;
    /// Error messages.
    pub const ERROR_TEXT: Color32 = Color32::from_rgb(0xff, 0x8a, 0x80);
    /// Warnings.
    pub const WARNING_TEXT: Color32 = Color32::from_rgb(0xff, 0xd5, 0x4f);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG contrast ratio between two colours (1 = none, 21 = black on white).
    fn contrast(a: Color32, b: Color32) -> f32 {
        fn luminance(c: Color32) -> f32 {
            let channel = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.040_45 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
        }
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn text_is_readable_in_both_themes() {
        for (name, visuals) in [("light", light_visuals()), ("dark", dark_visuals())] {
            let panel = visuals.panel_fill;
            let checks = [
                ("normal text", visuals.text_color(), panel),
                ("bold text", visuals.strong_text_color(), panel),
                ("weak text", visuals.weak_text_color(), panel),
                (
                    "button text",
                    visuals.widgets.inactive.text_color(),
                    visuals.widgets.inactive.bg_fill,
                ),
                (
                    "pressed button text",
                    visuals.widgets.active.text_color(),
                    visuals.widgets.active.bg_fill,
                ),
            ];
            for (what, fg, bg) in checks {
                let ratio = contrast(fg, bg);
                assert!(
                    ratio >= 3.0,
                    "{name} theme: {what} has contrast {ratio:.1}, below 3"
                );
            }
        }
    }

    #[test]
    fn status_colours_meet_aa_on_the_panel() {
        for (name, visuals) in [("light", light_visuals()), ("dark", dark_visuals())] {
            let panel = visuals.panel_fill;
            let status = status(&visuals);
            for (what, colour) in [
                ("error", status.error),
                ("warning", status.warning),
                ("success", status.success),
                ("muted", status.muted),
                ("egui error", visuals.error_fg_color),
                ("egui warning", visuals.warn_fg_color),
                ("egui weak text", visuals.weak_text_color()),
            ] {
                let ratio = contrast(colour, panel);
                assert!(
                    ratio >= 4.5,
                    "{name} theme: {what} has contrast {ratio:.2}, below 4.5"
                );
            }
        }
    }

    #[test]
    fn control_edges_are_visible() {
        for (name, visuals) in [("light", light_visuals()), ("dark", dark_visuals())] {
            let edge = visuals.widgets.inactive.bg_stroke;
            assert!(edge.width >= 1.0, "{name} theme: inputs have no edge");
            let ratio = contrast(edge.color, visuals.panel_fill);
            assert!(
                ratio >= 3.0,
                "{name} theme: control edge has contrast {ratio:.2}, below 3"
            );
        }
    }

    #[test]
    fn buttons_paint_the_theme_fill() {
        for visuals in [light_visuals(), dark_visuals()] {
            let widgets = &visuals.widgets;
            for widget in [&widgets.inactive, &widgets.hovered, &widgets.active] {
                assert_eq!(widget.weak_bg_fill, widget.bg_fill);
            }
        }
    }

    #[test]
    fn disabled_text_is_dimmer_but_readable() {
        for (name, visuals) in [("light", light_visuals()), ("dark", dark_visuals())] {
            let panel = visuals.panel_fill;
            let text = visuals.widgets.inactive.text_color();
            // egui fades a disabled widget by multiplying its alpha; blend it over the
            // panel to get the colour that reaches the screen.
            let faded = visuals.disable(text);
            let a = f32::from(faded.a()) / 255.0;
            let blend = |c: u8, p: u8| (f32::from(c) + f32::from(p) * (1.0 - a)).round() as u8;
            let shown = Color32::from_rgb(
                blend(faded.r(), panel.r()),
                blend(faded.g(), panel.g()),
                blend(faded.b(), panel.b()),
            );
            let disabled = contrast(shown, panel);
            let enabled = contrast(text, panel);
            assert!(
                disabled >= 3.0,
                "{name} theme: disabled text has contrast {disabled:.2}, below 3"
            );
            assert!(
                disabled < enabled,
                "{name} theme: disabled text isn't dimmer than enabled text"
            );
        }
    }

    #[test]
    fn bundled_fonts_load() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        Theme::Dark.apply(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        ctx.fonts_mut(|fonts| {
            for family in [
                egui::FontFamily::Proportional,
                egui::FontFamily::Monospace,
                numbers_family(),
            ] {
                // egui's own fonts behind ours still draw the symbols the app uses.
                for text in ["Il1 O0 5S", "✔", "⚠", "…", "°", "•"] {
                    assert!(
                        fonts.has_glyphs(&egui::FontId::new(15.0, family.clone()), text),
                        "{family:?} can't draw {text:?}"
                    );
                }
            }
        });
    }
}
