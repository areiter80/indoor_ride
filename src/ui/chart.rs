//! A workout's power profile: each step drawn as tall as its target in % of FTP, coloured
//! by zone. A band shows its range behind the midpoint ERG holds, a ramp slopes, a free
//! ride is a grey hatched block, and a lap step (no fixed length) gets a nominal width
//! with a dashed end. Hovering a step names it.

use egui::{Align2, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};

use crate::metrics::workout_stats::ZoneBounds;
use crate::ui::format::clock;
use crate::ui::theme::zone_colors::power_zone_color;
use crate::ui::widgets::accessible_name;
use crate::workouts::shorthand::step_text;
use crate::workouts::types::{Length, Power, PowerRange, Target, Workout};

/// One step as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// The step's number before repeats are expanded, from 1: the `n`th step line.
    pub source: usize,
    /// Where it starts and how wide it is, in seconds (a lap step's width is nominal).
    pub start: f64,
    pub width: f64,
    pub shape: Level,
    pub is_lap: bool,
    /// The step line, e.g. "4m 88-93% 90rpm".
    pub text: String,
}

/// How high a step is, in % of FTP.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Level {
    Steady(f64),
    /// Low and high end of a band; ERG holds the middle.
    Band(f64, f64),
    /// From and to.
    Ramp(f64, f64),
    FreeRide,
}

impl Level {
    fn peak(self) -> f64 {
        match self {
            Level::Steady(p) => p,
            Level::Band(_, high) => high,
            Level::Ramp(a, b) => a.max(b),
            Level::FreeRide => 0.0,
        }
    }
}

/// What a screen reader says for a chart: how many steps, how long, how hard.
fn summary(segments: &[Segment], end: &str) -> String {
    let peak = segments.iter().map(|s| s.shape.peak()).fold(0.0, f64::max);
    let steps = segments.len();
    let noun = if steps == 1 { "step" } else { "steps" };
    if peak > 0.0 {
        format!("Workout chart: {steps} {noun}, {end}, peak {peak:.0}% of FTP")
    } else {
        format!("Workout chart: {steps} {noun}, {end}")
    }
}

/// The segments of `workout` at `ftp_watts`, in riding order with repeats expanded. A lap
/// step is drawn as wide as `max(60 s, 5% of the fixed time)`.
pub fn segments(workout: &Workout, ftp_watts: u16) -> Vec<Segment> {
    let ftp = f64::from(ftp_watts.max(1));
    let percent = |power: Power| match power {
        Power::PercentFtp(p) => p,
        Power::Watts(w) => f64::from(w) * 100.0 / ftp,
    };
    let range = |range: PowerRange| {
        let (a, b) = range.ends();
        (percent(a), percent(b))
    };
    let lap_width = (f64::from(workout.seconds()) * 0.05).max(60.0);
    let mut start = 0.0;
    let mut out = Vec::new();
    for (block_index, block) in workout.blocks.iter().enumerate() {
        let first = workout.blocks[..block_index]
            .iter()
            .map(|b| b.steps.len())
            .sum::<usize>();
        for _ in 0..block.repeat {
            for (index, step) in block.steps.iter().enumerate() {
                let (width, is_lap) = match step.length {
                    Length::Seconds(s) => (f64::from(s), false),
                    Length::Lap => (lap_width, true),
                };
                let shape = match step.target {
                    Target::Steady(p) => Level::Steady(percent(p)),
                    Target::Band(r) => {
                        let (a, b) = range(r);
                        Level::Band(a, b)
                    }
                    Target::Ramp(r) => {
                        let (a, b) = range(r);
                        Level::Ramp(a, b)
                    }
                    Target::FreeRide => Level::FreeRide,
                };
                out.push(Segment {
                    source: first + index + 1,
                    start,
                    width,
                    shape,
                    is_lap,
                    text: step_text(step),
                });
                start += width;
            }
        }
    }
    out
}

/// Draw `workout`'s profile `height` points tall across the available width. Returns the
/// step under the pointer, by its number before repeats (the `n`th step line).
pub fn workout_chart(
    ui: &mut Ui,
    workout: &Workout,
    ftp_watts: u16,
    zones: &ZoneBounds,
    height: f32,
) -> Option<usize> {
    let end = if workout.has_laps() {
        format!("{}+", clock(workout.seconds()))
    } else {
        clock(workout.seconds())
    };
    let segments = segments(workout, ftp_watts);
    profile(ui, &segments, &[], None, end, ftp_watts, zones, height)
}

/// The steps of a ride as ridden: each step as long as it was ridden (skips, open-ended
/// steps and an early end included), at its planned level. `ridden_seconds` is in riding
/// order, one per step (see `metrics::debrief`); steps not ridden are left out.
pub fn ridden_segments(workout: &Workout, ftp_watts: u16, ridden_seconds: &[u32]) -> Vec<Segment> {
    let mut start = 0.0;
    let mut out = Vec::new();
    for (mut segment, &seconds) in segments(workout, ftp_watts).into_iter().zip(ridden_seconds) {
        if seconds == 0 {
            continue;
        }
        segment.start = start;
        segment.width = f64::from(seconds);
        segment.is_lap = false;
        start += segment.width;
        out.push(segment);
    }
    out
}

/// A ride's plan as ridden (see [`ridden_segments`]) with the power ridden over it:
/// `power` is `(second, % of FTP)`, already smoothed. Returns the step under the pointer.
pub fn ride_chart(
    ui: &mut Ui,
    segments: &[Segment],
    power: &[(f64, f64)],
    ftp_watts: u16,
    zones: &ZoneBounds,
    height: f32,
) -> Option<usize> {
    let end = clock(segments.last().map_or(0.0, |s| s.start + s.width) as u32);
    profile(ui, segments, &[power], None, end, ftp_watts, zones, height)
}

/// A workout being ridden: the whole plan, the power ridden so far over it (`power`, in
/// runs of `(plan second, % of FTP)`, broken where a step was skipped), and a line at
/// `at`, the plan second the rider is at.
#[allow(clippy::too_many_arguments)]
pub fn live_chart(
    ui: &mut Ui,
    segments: &[Segment],
    power: &[Vec<(f64, f64)>],
    at: f64,
    end: String,
    ftp_watts: u16,
    zones: &ZoneBounds,
    height: f32,
) -> Option<usize> {
    let runs: Vec<&[(f64, f64)]> = power.iter().map(Vec::as_slice).collect();
    profile(ui, segments, &runs, Some(at), end, ftp_watts, zones, height)
}

/// Draw the segments, lines over them for each run of `overlay` with points, and a
/// marker at the plan second `marker`.
#[allow(clippy::too_many_arguments)]
fn profile(
    ui: &mut Ui,
    segments: &[Segment],
    overlay: &[&[(f64, f64)]],
    marker: Option<f64>,
    end: String,
    ftp_watts: u16,
    zones: &ZoneBounds,
    height: f32,
) -> Option<usize> {
    let width = ui.available_width().max(100.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let response = accessible_name(response, summary(segments, &end));
    if !ui.is_rect_visible(rect) || segments.is_empty() {
        return None;
    }
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    let weak = visuals.weak_text_color();
    painter.rect_filled(rect, 4.0, visuals.extreme_bg_color);

    let font = FontId::proportional(11.0);
    let plot = Rect::from_min_max(
        rect.min + Vec2::new(4.0, 6.0),
        rect.max - Vec2::new(4.0, 16.0),
    );
    let total: f64 = segments.last().map_or(1.0, |s| s.start + s.width).max(1.0);
    let top = segments
        .iter()
        .map(|s| s.shape.peak())
        .chain(
            overlay
                .iter()
                .flat_map(|run| run.iter())
                .map(|(_, p)| p.min(200.0)),
        )
        .fold(120.0, f64::max)
        .div_euclid(10.0)
        * 10.0
        + 10.0;
    let x = |seconds: f64| plot.left() + (seconds / total) as f32 * plot.width();
    let y = |percent: f64| plot.bottom() - (percent / top) as f32 * plot.height();
    let colour = |percent: f64| {
        let zone = zones.zone_of(percent * f64::from(ftp_watts) / 100.0, ftp_watts);
        power_zone_color(u8::try_from(zone + 1).unwrap_or(7))
    };

    // FTP and 50% lines.
    for (percent, label) in [(100.0, "FTP"), (50.0, "50%")] {
        let at = y(percent);
        painter.line_segment(
            [Pos2::new(plot.left(), at), Pos2::new(plot.right(), at)],
            Stroke::new(1.0_f32, weak.gamma_multiply(0.5)),
        );
        painter.text(
            Pos2::new(plot.right() - 2.0, at - 1.0),
            Align2::RIGHT_BOTTOM,
            label,
            font.clone(),
            weak,
        );
    }

    let hover = response
        .hover_pos()
        .filter(|p| plot.x_range().contains(p.x));
    let mut hovered = None;
    let base = plot.bottom();
    for segment in segments {
        let (left, right) = (x(segment.start), x(segment.start + segment.width));
        let gap = if right - left > 3.0 { 0.5 } else { 0.0 };
        let (left, right) = (left + gap, right - gap);
        match segment.shape {
            Level::Steady(p) => {
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(left, y(p)), Pos2::new(right, base)),
                    0.0,
                    colour(p),
                );
            }
            Level::Band(low, high) => {
                let middle = (low + high) / 2.0;
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(left, y(high)), Pos2::new(right, y(low))),
                    0.0,
                    colour(middle).gamma_multiply(0.35),
                );
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(left, y(middle)), Pos2::new(right, base)),
                    0.0,
                    colour(middle),
                );
            }
            Level::Ramp(from, to) => {
                // Thin slices, each in its own zone's colour, drawn as one shape per run of
                // the same colour so the edges between slices don't show as stripes.
                let slices = ((right - left) / 3.0).ceil().max(1.0) as usize;
                let level = |t: f32| from + (to - from) * f64::from(t);
                let at = |t: f32| left + (right - left) * t;
                let mut run_start = 0.0_f32;
                for i in 0..slices {
                    let a = i as f32 / slices as f32;
                    let b = (i + 1) as f32 / slices as f32;
                    let fill = colour(level((a + b) / 2.0));
                    let next = (i + 1 < slices).then(|| {
                        let c = (i + 2) as f32 / slices as f32;
                        colour(level((b + c) / 2.0))
                    });
                    if next == Some(fill) {
                        continue;
                    }
                    painter.add(Shape::convex_polygon(
                        vec![
                            Pos2::new(at(run_start), base),
                            Pos2::new(at(run_start), y(level(run_start))),
                            Pos2::new(at(b), y(level(b))),
                            Pos2::new(at(b), base),
                        ],
                        fill,
                        Stroke::NONE,
                    ));
                    run_start = b;
                }
            }
            Level::FreeRide => {
                let block = Rect::from_min_max(Pos2::new(left, y(40.0)), Pos2::new(right, base));
                painter.rect_filled(block, 0.0, weak.gamma_multiply(0.35));
                let mut hatch = block.left() - block.height();
                while hatch < block.right() {
                    let from = Pos2::new(hatch.max(block.left()), base);
                    let to_x = (hatch + block.height()).min(block.right());
                    let to = Pos2::new(to_x, base - (to_x - hatch));
                    let from = Pos2::new(from.x, base - (from.x - hatch));
                    painter
                        .line_segment([from, to], Stroke::new(1.0_f32, weak.gamma_multiply(0.6)));
                    hatch += 6.0;
                }
            }
        }
        if segment.is_lap {
            let peak = y(segment.shape.peak().max(40.0));
            let mut at = peak;
            while at < base {
                let end = (at + 3.0).min(base);
                painter.line_segment(
                    [Pos2::new(right, at), Pos2::new(right, end)],
                    Stroke::new(1.5_f32, visuals.strong_text_color()),
                );
                at += 6.0;
            }
            painter.text(
                Pos2::new((left + right) / 2.0, peak - 1.0),
                Align2::CENTER_BOTTOM,
                "lap",
                font.clone(),
                weak,
            );
        }
        if hover.is_some_and(|p| p.x >= left - gap && p.x < right + gap) {
            hovered = Some(segment);
            painter.rect_stroke(
                Rect::from_min_max(Pos2::new(left, plot.top()), Pos2::new(right, base)),
                0.0,
                Stroke::new(1.5_f32, visuals.strong_text_color()),
                egui::StrokeKind::Inside,
            );
        }
    }

    for run in overlay.iter().filter(|run| run.len() > 1) {
        let line: Vec<Pos2> = run
            .iter()
            .map(|&(at, percent)| Pos2::new(x(at), y(percent.clamp(0.0, top))))
            .collect();
        painter.add(Shape::line(
            line,
            Stroke::new(2.0_f32, visuals.strong_text_color()),
        ));
    }
    if let Some(at) = marker {
        // Where the rider is: a line through the plot with a notch on top.
        let at_x = x(at.clamp(0.0, total));
        let strong = visuals.strong_text_color();
        painter.line_segment(
            [Pos2::new(at_x, plot.top()), Pos2::new(at_x, base)],
            Stroke::new(2.5_f32, strong),
        );
        painter.add(Shape::convex_polygon(
            vec![
                Pos2::new(at_x - 6.0, rect.top()),
                Pos2::new(at_x + 6.0, rect.top()),
                Pos2::new(at_x, plot.top() + 4.0),
            ],
            strong,
            Stroke::NONE,
        ));
    }

    // Time along the bottom, up to the first lap step (after it, times depend on the
    // rider).
    let known = segments
        .iter()
        .find(|s| s.is_lap)
        .map_or(total, |s| s.start);
    let tick = [60.0, 300.0, 600.0, 900.0, 1800.0, 3600.0]
        .into_iter()
        .find(|t| total / t <= 8.0)
        .unwrap_or(3600.0);
    let mut at = tick;
    while at < known - tick / 3.0 {
        painter.text(
            Pos2::new(x(at), rect.bottom() - 2.0),
            Align2::CENTER_BOTTOM,
            clock(at as u32),
            font.clone(),
            weak,
        );
        at += tick;
    }
    painter.text(
        Pos2::new(plot.right(), rect.bottom() - 2.0),
        Align2::RIGHT_BOTTOM,
        end,
        font,
        weak,
    );

    let segment = hovered?;
    let watts = |p: f64| (p * f64::from(ftp_watts) / 100.0).round();
    let power = match segment.shape {
        Level::Steady(p) => format!("{:.0} W", watts(p)),
        Level::Band(a, b) => format!("{:.0}-{:.0} W", watts(a), watts(b)),
        Level::Ramp(a, b) => format!("{:.0} to {:.0} W", watts(a), watts(b)),
        Level::FreeRide => "no ERG target".to_string(),
    };
    let start = if lap_before(segments, segment) {
        String::new()
    } else {
        format!(", from {}", clock(segment.start as u32))
    };
    response.on_hover_text(format!(
        "Step {}: {} ({power}{start})",
        segment.source, segment.text
    ));
    Some(segment.source)
}

/// Whether a lap step comes before `segment`, so its start time isn't known.
fn lap_before(segments: &[Segment], segment: &Segment) -> bool {
    segments
        .iter()
        .take_while(|s| s.start < segment.start)
        .any(|s| s.is_lap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::render_check::painted_text;
    use crate::workouts::shorthand::read_shorthand;

    fn zones() -> ZoneBounds {
        ZoneBounds {
            tops: [55.0, 75.0, 90.0, 105.0, 120.0, 150.0],
            sweet_spot: (88.0, 94.0),
        }
    }

    const WORKOUT: &str =
        "Warmup\n- 10m ramp 50-75%\n\nMain 2x\n- 4m 88-93%\n- 2m 100w\n\n- lap freeride\n";

    #[test]
    fn segments_follow_the_steps_with_repeats_expanded() {
        let workout = read_shorthand(WORKOUT, "W").unwrap();
        let segments = segments(&workout, 200);
        let summary: Vec<(usize, f64, f64, Level, bool)> = segments
            .iter()
            .map(|s| (s.source, s.start, s.width, s.shape, s.is_lap))
            .collect();
        assert_eq!(
            summary,
            vec![
                (1, 0.0, 600.0, Level::Ramp(50.0, 75.0), false),
                (2, 600.0, 240.0, Level::Band(88.0, 93.0), false),
                (3, 840.0, 120.0, Level::Steady(50.0), false),
                (2, 960.0, 240.0, Level::Band(88.0, 93.0), false),
                (3, 1200.0, 120.0, Level::Steady(50.0), false),
                // A lap step is 5% of the 22 fixed minutes wide, but at least a minute.
                (4, 1320.0, 66.0, Level::FreeRide, true),
            ]
        );
        assert_eq!(segments[1].text, "4m 88-93%");
    }

    #[test]
    fn screen_readers_get_a_summary_of_the_chart() {
        let workout = read_shorthand(WORKOUT, "W").unwrap();
        let segments = segments(&workout, 200);
        assert_eq!(
            summary(&segments, "22:00+"),
            "Workout chart: 6 steps, 22:00+, peak 93% of FTP"
        );
    }

    #[test]
    fn the_chart_draws_its_lines_and_times() {
        let workout = read_shorthand(WORKOUT, "W").unwrap();
        let texts = painted_text(|ui| {
            workout_chart(ui, &workout, 200, &zones(), 150.0);
        });
        for needle in ["FTP", "50%", "lap", "5:00", "22:00+"] {
            assert!(texts.iter().any(|t| t == needle), "{needle}: {texts:?}");
        }
    }
}
