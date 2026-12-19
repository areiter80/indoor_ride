//! UI theme definitions.
//!
//! T052: Implement dark theme colors
//! T061: Integrate dark-light crate for system theme detection
//! T062: Implement ThemePreference enum handling
//! T063: Add system theme polling
//! T064: Implement smooth theme transition

use egui::{
    Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Style, TextStyle, Visuals,
};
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
    /// Muted text: at least 4.5:1 on the panel.
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x9a, 0x9a, 0xa6);
    /// Accent color (blue)
    pub const ACCENT: Color32 = Color32::from_rgb(66, 133, 244);
    /// Success color (green): at least 4.5:1 on the panel.
    pub const SUCCESS: Color32 = Color32::from_rgb(0x4c, 0xc3, 0x8a);
    /// Warning color (amber): at least 4.5:1 on the panel.
    pub const WARNING: Color32 = Color32::from_rgb(251, 188, 4);
    /// Error color (red): at least 4.5:1 on the panel.
    pub const ERROR: Color32 = Color32::from_rgb(0xf2, 0x76, 0x6b);
    /// Separators and lines.
    pub const BORDER: Color32 = Color32::from_rgb(60, 60, 70);
    /// The edge of a control (text field, checkbox, button): at least 3:1 on the panel.
    pub const CONTROL_BORDER: Color32 = Color32::from_rgb(110, 110, 122);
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
    /// Muted text: at least 4.5:1 on the panel.
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x6b, 0x6b, 0x76);
    /// Accent color (blue)
    pub const ACCENT: Color32 = Color32::from_rgb(26, 115, 232);
    /// Success color (green): at least 4.5:1 on the panel.
    pub const SUCCESS: Color32 = Color32::from_rgb(24, 128, 56);
    /// Warning color (dark amber, since yellow can't be read on white): at least 4.5:1.
    pub const WARNING: Color32 = Color32::from_rgb(0x8a, 0x5a, 0x00);
    /// Error color (red): at least 4.5:1 on the panel.
    pub const ERROR: Color32 = Color32::from_rgb(0xb3, 0x26, 0x1e);
    /// Separators and lines.
    pub const BORDER: Color32 = Color32::from_rgb(218, 218, 224);
    /// The edge of a control (text field, checkbox, button): at least 3:1 on the panel.
    pub const CONTROL_BORDER: Color32 = Color32::from_rgb(118, 118, 126);
}

/// The colours one theme gives the parts of egui's visuals that both themes set alike.
struct Tokens {
    text_secondary: Color32,
    warning: Color32,
    error: Color32,
    control_border: Color32,
}

/// Sets what both themes share: status colours, the colours buttons actually paint
/// (`weak_bg_fill`), visible control edges, a 2-point focus ring and readable disabled
/// text.
fn finish(visuals: &mut Visuals, tokens: &Tokens) {
    visuals.error_fg_color = tokens.error;
    visuals.warn_fg_color = tokens.warning;
    visuals.weak_text_color = Some(tokens.text_secondary);

    // Buttons paint `weak_bg_fill`; checkboxes and others paint `bg_fill`.
    let widgets = &mut visuals.widgets;
    for state in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        state.weak_bg_fill = state.bg_fill;
    }
    // egui leaves resting controls without an edge, which hides text fields and
    // checkboxes on the panel.
    widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, tokens.control_border);
    // A focused control is drawn in the pressed style; a thicker edge shows from the bike.
    widgets.active.bg_stroke.width = 2.0;
    visuals.selection.stroke.width = 2.0;
    // egui's 0.5 leaves disabled text near 2:1; 0.7 keeps it readable but weaker.
    visuals.disabled_alpha = 0.7;
}

/// Create dark theme visuals.
fn dark_visuals() -> Visuals {
    let mut visuals = Visuals::dark();

    visuals.window_fill = DarkTheme::PANEL_BG;
    visuals.panel_fill = DarkTheme::PANEL_BG;
    visuals.faint_bg_color = DarkTheme::CARD_BG;
    visuals.extreme_bg_color = DarkTheme::BACKGROUND;

    visuals.widgets.noninteractive.bg_fill = DarkTheme::CARD_BG;
    visuals.widgets.inactive.bg_fill = DarkTheme::CARD_BG;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(50, 50, 62);
    visuals.widgets.active.bg_fill = DarkTheme::ACCENT;

    visuals.selection.bg_fill = DarkTheme::ACCENT.linear_multiply(0.4);
    visuals.selection.stroke.color = DarkTheme::ACCENT;

    visuals.widgets.noninteractive.fg_stroke.color = DarkTheme::TEXT_PRIMARY;
    visuals.widgets.inactive.fg_stroke.color = DarkTheme::TEXT_SECONDARY;
    visuals.widgets.hovered.fg_stroke.color = DarkTheme::TEXT_PRIMARY;
    visuals.widgets.active.fg_stroke.color = DarkTheme::TEXT_PRIMARY;

    visuals.widgets.noninteractive.bg_stroke.color = DarkTheme::BORDER;

    finish(
        &mut visuals,
        &Tokens {
            text_secondary: DarkTheme::TEXT_SECONDARY,
            warning: DarkTheme::WARNING,
            error: DarkTheme::ERROR,
            control_border: DarkTheme::CONTROL_BORDER,
        },
    );
    visuals
}

/// Create light theme visuals.
fn light_visuals() -> Visuals {
    let mut visuals = Visuals::light();

    visuals.window_fill = LightTheme::PANEL_BG;
    visuals.panel_fill = LightTheme::PANEL_BG;
    visuals.faint_bg_color = LightTheme::CARD_BG;
    visuals.extreme_bg_color = LightTheme::BACKGROUND;

    visuals.widgets.noninteractive.bg_fill = LightTheme::CARD_BG;
    visuals.widgets.inactive.bg_fill = LightTheme::CARD_BG;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(230, 230, 235);
    // egui draws bold (`strong`) text in the pressed-widget text colour, so that colour
    // must be readable on the panel as well as on a pressed button: dark text on a pale
    // accent, not white on the accent (white made every bold label invisible).
    visuals.widgets.active.bg_fill = Color32::from_rgb(210, 227, 252);

    visuals.selection.bg_fill = LightTheme::ACCENT.linear_multiply(0.2);
    visuals.selection.stroke.color = LightTheme::ACCENT;

    visuals.widgets.noninteractive.fg_stroke.color = LightTheme::TEXT_PRIMARY;
    visuals.widgets.inactive.fg_stroke.color = LightTheme::TEXT_SECONDARY;
    visuals.widgets.hovered.fg_stroke.color = LightTheme::TEXT_PRIMARY;
    visuals.widgets.active.fg_stroke.color = LightTheme::TEXT_PRIMARY;

    visuals.widgets.noninteractive.bg_stroke.color = LightTheme::BORDER;

    finish(
        &mut visuals,
        &Tokens {
            text_secondary: LightTheme::TEXT_SECONDARY,
            warning: LightTheme::WARNING,
            error: LightTheme::ERROR,
            control_border: LightTheme::CONTROL_BORDER,
        },
    );
    visuals
}

/// Text sizes in points. Body text is 15 so it can be read from the bike.
pub mod type_scale {
    pub const SMALL: f32 = 12.0;
    pub const BODY: f32 = 15.0;
    pub const BUTTON: f32 = 15.0;
    pub const MONOSPACE: f32 = 15.0;
    pub const HEADING: f32 = 24.0;
    /// A titled group within a screen, between body text and the screen's heading.
    pub const SECTION: f32 = 18.0;
}

const TEXT_FONT: &str = "Atkinson Hyperlegible Next";
const NUMBER_FONT: &str = "Atkinson Hyperlegible Mono";
const BIG_NUMBER_FONT: &str = "Atkinson Hyperlegible Mono SemiBold";

/// The ride screen's big numbers: Atkinson Hyperlegible Mono at weight 600, so they read
/// from the saddle.
pub fn big_numbers() -> FontFamily {
    FontFamily::Name(BIG_NUMBER_FONT.into())
}

/// The app's fonts (see `assets/fonts/SOURCE.md`), in front of egui's own, which stay as
/// fallbacks for symbols such as arrows and check marks that these fonts don't have.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        TEXT_FONT.to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        NUMBER_FONT.to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/AtkinsonHyperlegibleMono-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        BIG_NUMBER_FONT.to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/AtkinsonHyperlegibleMono-SemiBold.ttf"
        ))),
    );
    // The bold numbers fall back to the regular ones, then egui's, like the others.
    let mut big = vec![BIG_NUMBER_FONT.to_owned()];
    big.extend(fonts.families[&FontFamily::Monospace].iter().cloned());
    for (family, font) in [
        (FontFamily::Proportional, TEXT_FONT),
        (FontFamily::Monospace, NUMBER_FONT),
    ] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, font.to_owned());
    }
    big.insert(1, NUMBER_FONT.to_owned());
    fonts.families.insert(big_numbers(), big);
    fonts
}

/// Text sizes for every text style.
fn set_text_styles(style: &mut Style) {
    use type_scale::*;
    style.text_styles = [
        (TextStyle::Small, FontId::proportional(SMALL)),
        (TextStyle::Body, FontId::proportional(BODY)),
        (TextStyle::Button, FontId::proportional(BUTTON)),
        (TextStyle::Monospace, FontId::monospace(MONOSPACE)),
        (TextStyle::Heading, FontId::proportional(HEADING)),
    ]
    .into();
}

/// Spacing in points, on a 4-point scale.
pub mod spacing {
    /// Space around each screen's content.
    pub const SCREEN_MARGIN: i8 = 16;
    /// Height of buttons, text fields and other controls: above macOS's 20-point
    /// minimum, and short enough for the 800×600 window.
    pub const CONTROL_HEIGHT: f32 = 26.0;
    /// Space inside a button around its text.
    pub const BUTTON_PADDING: [f32; 2] = [10.0, 4.0];
    /// Space between neighbouring widgets.
    pub const ITEM_SPACING: [f32; 2] = [8.0, 6.0];
}

/// Spacing and control sizes.
fn set_spacing(style: &mut Style) {
    let space = &mut style.spacing;
    space.interact_size.y = spacing::CONTROL_HEIGHT;
    space.button_padding = spacing::BUTTON_PADDING.into();
    space.item_spacing = spacing::ITEM_SPACING.into();
}

/// Fonts, text sizes and spacing for the whole app. Call once, when the app starts;
/// colours come separately from [`Theme::visuals`], which can change while it runs.
pub fn install(ctx: &Context) {
    ctx.set_fonts(fonts());
    ctx.all_styles_mut(|style| {
        set_text_styles(style);
        set_spacing(style);
    });
}

/// Green for "done" and "connected": at least 4.5:1 on the panel of either theme.
pub fn success_color(visuals: &Visuals) -> Color32 {
    if visuals.dark_mode {
        DarkTheme::SUCCESS
    } else {
        LightTheme::SUCCESS
    }
}

/// The fill of a screen's main action. White text on it is at least 4.5:1.
pub fn primary_fill(visuals: &Visuals) -> Color32 {
    if visuals.dark_mode {
        Color32::from_rgb(0x25, 0x63, 0xeb)
    } else {
        LightTheme::ACCENT
    }
}

/// The text colour on [`primary_fill`].
pub const ON_PRIMARY: Color32 = Color32::WHITE;

/// Power zone colors for display.
pub mod zone_colors {
    use egui::Color32;

    /// Default zone colors. Each zone keeps its usual hue, and neighbouring zones also
    /// differ in lightness (1.5:1 or more), so they stay apart for colour-blind eyes.
    pub const Z1_RECOVERY: Color32 = Color32::from_rgb(0x8e, 0x8e, 0x98);
    pub const Z2_ENDURANCE: Color32 = Color32::from_rgb(0x2d, 0x6b, 0xd6);
    pub const Z3_TEMPO: Color32 = Color32::from_rgb(0x27, 0xa3, 0x5e);
    pub const Z4_THRESHOLD: Color32 = Color32::from_rgb(0xf2, 0xc2, 0x00);
    pub const Z5_VO2MAX: Color32 = Color32::from_rgb(0xe5, 0x7e, 0x10);
    pub const Z6_ANAEROBIC: Color32 = Color32::from_rgb(0xb3, 0x26, 0x1e);
    pub const Z7_NEUROMUSCULAR: Color32 = Color32::from_rgb(0xc7, 0x7d, 0xe8);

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

/// The ride screen's colours. It fills the window with the current zone's colour and
/// draws white text on it, in either theme.
pub mod ride {
    use egui::Color32;

    /// Zones 1 to 7: grey, blue, green, yellow, orange, red, purple, as in
    /// [`super::zone_colors`] but dark enough for white numbers (4.5:1 or more).
    pub const ZONE_BACKGROUNDS: [Color32; 7] = [
        Color32::from_rgb(0x4a, 0x4f, 0x57),
        Color32::from_rgb(0x1f, 0x4e, 0x8c),
        Color32::from_rgb(0x1e, 0x6b, 0x3a),
        Color32::from_rgb(0x8a, 0x6d, 0x00),
        Color32::from_rgb(0xa0, 0x46, 0x1a),
        Color32::from_rgb(0x9b, 0x1c, 0x1c),
        Color32::from_rgb(0x5b, 0x2a, 0x86),
    ];
    /// The background when paused, not in ERG, or without a target.
    pub const NEUTRAL: Color32 = Color32::from_rgb(0x2b, 0x2f, 0x36);
    pub const TEXT: Color32 = Color32::WHITE;
    pub const ERROR_TEXT: Color32 = Color32::from_rgb(0xff, 0x8a, 0x80);
    pub const WARNING_TEXT: Color32 = Color32::from_rgb(0xff, 0xd5, 0x4f);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_buttons_and_success_text_are_readable() {
        for visuals in [dark_visuals(), light_visuals()] {
            let fill = primary_fill(&visuals);
            assert!(contrast(ON_PRIMARY, fill) >= 4.5, "on-primary text");
            assert!(
                contrast(fill, visuals.panel_fill) >= 3.0,
                "primary fill edge"
            );
            assert!(contrast(success_color(&visuals), visuals.panel_fill) >= 4.5);
        }
    }

    #[test]
    fn neighbouring_chart_zones_differ_in_lightness() {
        let zones: Vec<Color32> = (1..=7).map(zone_colors::power_zone_color).collect();
        for (i, pair) in zones.windows(2).enumerate() {
            let ratio = contrast(pair[0], pair[1]);
            assert!(ratio >= 1.5, "zones {} and {}: {ratio:.2}", i + 1, i + 2);
        }
    }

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
                    visuals.widgets.inactive.weak_bg_fill,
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

    /// Blends `fg` drawn at `alpha` over `bg`, as a disabled widget's text is.
    fn faded(fg: Color32, alpha: f32, bg: Color32) -> Color32 {
        let mix =
            |f: u8, b: u8| (f32::from(f) * alpha + f32::from(b) * (1.0 - alpha)).round() as u8;
        Color32::from_rgb(
            mix(fg.r(), bg.r()),
            mix(fg.g(), bg.g()),
            mix(fg.b(), bg.b()),
        )
    }

    /// WCAG 2.1 AA: text below 18 pt needs 4.5:1. Status and hint text is body size.
    #[test]
    fn status_and_hint_text_meet_wcag_aa() {
        let themes = [
            (
                "light",
                light_visuals(),
                LightTheme::TEXT_MUTED,
                LightTheme::SUCCESS,
            ),
            (
                "dark",
                dark_visuals(),
                DarkTheme::TEXT_MUTED,
                DarkTheme::SUCCESS,
            ),
        ];
        for (name, visuals, muted, success) in themes {
            let panel = visuals.panel_fill;
            let checks = [
                ("error text", visuals.error_fg_color),
                ("warning text", visuals.warn_fg_color),
                ("weak text", visuals.weak_text_color()),
                ("muted text", muted),
                ("success text", success),
                ("normal text", visuals.text_color()),
            ];
            for (what, fg) in checks {
                let ratio = contrast(fg, panel);
                assert!(
                    ratio >= 4.5,
                    "{name} theme: {what} has contrast {ratio:.2}, below 4.5"
                );
            }
        }
    }

    /// WCAG 2.1 AA 1.4.11: a control's edge needs 3:1 against what's around it, and
    /// disabled text stays readable.
    #[test]
    fn controls_are_visible_in_both_themes() {
        for (name, visuals) in [("light", light_visuals()), ("dark", dark_visuals())] {
            let panel = visuals.panel_fill;
            let edge = visuals.widgets.inactive.bg_stroke;
            assert!(
                edge.width >= 1.0,
                "{name} theme: resting controls have no edge"
            );
            let ratio = contrast(edge.color, panel);
            assert!(
                ratio >= 3.0,
                "{name} theme: control edge {ratio:.2}, below 3"
            );

            assert!(
                visuals.selection.stroke.width >= 2.0,
                "{name}: focus ring thin"
            );
            let ratio = contrast(visuals.selection.stroke.color, panel);
            assert!(ratio >= 3.0, "{name} theme: focus ring {ratio:.2}, below 3");

            let button = visuals.widgets.inactive;
            assert_eq!(button.weak_bg_fill, button.bg_fill, "{name}: button fill");
            let disabled = faded(
                button.text_color(),
                visuals.disabled_alpha(),
                button.weak_bg_fill,
            );
            let ratio = contrast(disabled, button.weak_bg_fill);
            assert!(
                ratio >= 3.0,
                "{name} theme: disabled text {ratio:.2}, below 3"
            );
        }
    }

    /// The ride screen's white numbers can be read on every zone's colour.
    #[test]
    fn ride_numbers_are_readable_on_every_zone() {
        for (zone, background) in ride::ZONE_BACKGROUNDS
            .iter()
            .chain([&ride::NEUTRAL])
            .enumerate()
        {
            let ratio = contrast(ride::TEXT, *background);
            assert!(ratio >= 4.5, "zone {}: {ratio:.2}, below 4.5", zone + 1);
        }
    }
}
