//! One ride's totals, read back from its `.fit` file: shown when a ride ends and when
//! the rider opens a ride from the history.

use egui::{RichText, Ui};

use crate::recording::fit_summary::RideSummary;
use crate::storage::ride_history::RideEntry;
use crate::ui::format::{clock, with_unit};
use crate::ui::upload_status::{show_lines, UploadLine};
use crate::ui::widgets::{error_text, heading};

/// What the rider asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RideSummaryAction {
    /// Back to the ride history.
    Back,
    /// Show the ride's file in the rides folder.
    OpenFolder,
    /// Upload it to each service that's on, where it isn't already.
    Upload,
}

/// The ride summary screen.
#[derive(Debug, Default)]
pub struct RideSummaryScreen {
    /// The ride shown.
    pub ride: Option<RideEntry>,
    /// Where its uploads are; set by the app.
    pub uploads: Vec<UploadLine>,
    /// The upload button's label, while one makes sense; set by the app.
    pub upload_button: Option<&'static str>,
}

impl RideSummaryScreen {
    pub fn show(&mut self, ui: &mut Ui) -> Option<RideSummaryAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            if ui.button("⬅ Back").clicked() {
                action = Some(RideSummaryAction::Back);
            }
            if ui.button("Open folder").clicked() {
                action = Some(RideSummaryAction::OpenFolder);
            }
        });
        ui.add_space(8.0);
        let Some(ride) = &self.ride else {
            ui.label("No ride chosen.");
            return action;
        };
        heading(ui, &ride.title);
        match &ride.summary {
            Ok(summary) => {
                if let Some(started) = summary.started_at {
                    ui.label(started.format("%A %-d %B %Y, %H:%M").to_string());
                }
                ui.add_space(12.0);
                summary_grid(ui, summary, 36.0);
                if summary.ftp_watts.is_some_and(|ftp| ftp > 0) {
                    ui.add_space(8.0);
                    let ftp = summary.ftp_watts.unwrap_or_default();
                    ui.label(
                        RichText::new(format!("IF and TSS at the ride's FTP, {ftp} W.")).weak(),
                    );
                }
            }
            Err(error) => {
                ui.add_space(12.0);
                ui.label(error_text(ui, format!("{}: {error}", ride.name)));
            }
        }
        if !self.uploads.is_empty() || self.upload_button.is_some() {
            ui.add_space(12.0);
            show_lines(ui, &self.uploads, 16.0);
            if let Some(label) = self.upload_button {
                if ui.button(label).clicked() {
                    action = Some(RideSummaryAction::Upload);
                }
            }
        }
        ui.add_space(8.0);
        // The file's name; the whole path on hover (the label can be selected to copy it).
        let path = ride.path.display().to_string();
        let name = ride
            .path
            .file_name()
            .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
        ui.label(RichText::new(format!("Saved as {name}")).small().weak())
            .on_hover_text(path);
        action
    }
}

/// The totals as labelled numbers, five to a row, the numbers at `size`.
pub fn summary_grid(ui: &mut Ui, summary: &RideSummary, size: f32) {
    let items = summary_items(summary);
    for row in items.chunks(5) {
        ui.columns(5, |columns| {
            for (column, (label, value)) in columns.iter_mut().zip(row) {
                column.vertical_centered(|ui| {
                    ui.label(RichText::new(*label).size((size * 0.4).max(14.0)));
                    ui.label(RichText::new(value).size(size).strong());
                });
            }
        });
        ui.add_space(size * 0.3);
    }
}

/// What the grid shows, in order.
pub fn summary_items(summary: &RideSummary) -> Vec<(&'static str, String)> {
    vec![
        ("RIDING TIME", clock(summary.timer_seconds)),
        ("AVG POWER", with_unit(summary.avg_power, "W")),
        ("NORMALIZED", with_unit(summary.normalized_power, "W")),
        (
            "IF",
            summary
                .intensity_factor()
                .map_or_else(|| "--".to_string(), |f| format!("{f:.2}")),
        ),
        (
            "TSS",
            summary
                .tss()
                .map_or_else(|| "--".to_string(), |t| format!("{t:.0}")),
        ),
        (
            "WORK",
            with_unit(summary.work_kilojoules().map(|kj| kj.round()), "kJ"),
        ),
        ("MAX POWER", with_unit(summary.max_power, "W")),
        ("AVG HR", with_unit(summary.avg_heart_rate, "bpm")),
        ("MAX HR", with_unit(summary.max_heart_rate, "bpm")),
        ("AVG CADENCE", with_unit(summary.avg_cadence, "rpm")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::render_check::{assert_shows, painted_text};
    use chrono::{Local, TimeZone};
    use std::path::PathBuf;

    fn summary() -> RideSummary {
        RideSummary {
            started_at: Some(Local.with_ymd_and_hms(2026, 12, 14, 18, 5, 0).unwrap()),
            timer_seconds: 3600,
            elapsed_seconds: 3700,
            distance_meters: 30_000.0,
            avg_power: Some(190),
            max_power: Some(420),
            normalized_power: Some(200),
            avg_heart_rate: Some(141),
            max_heart_rate: None,
            avg_cadence: Some(89),
            calories: Some(684),
            ftp_watts: Some(250),
            laps: 3,
        }
    }

    #[test]
    fn the_totals_are_shown_with_if_tss_and_work() {
        let mut screen = RideSummaryScreen {
            ride: Some(RideEntry {
                path: PathBuf::from("/rides/2026-12-14 1805 Sweet spot.fit"),
                name: "2026-12-14 1805 Sweet spot".into(),
                title: "Sweet spot".into(),
                summary: Ok(summary()),
            }),
            uploads: vec![UploadLine {
                text: "Strava: not uploaded: bad file".to_string(),
                tone: crate::ui::upload_status::Tone::Problem,
            }],
            upload_button: Some("Try again"),
        };
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for needle in [
            "Sweet spot",
            "Monday 14 December 2026, 18:05",
            "RIDING TIME",
            "1:00:00",
            "190 W",
            "200 W",
            "0.80",
            "64",
            "684 kJ",
            "420 W",
            "141 bpm",
            "89 rpm",
            "IF and TSS at the ride's FTP, 250 W.",
            "Strava: not uploaded: bad file",
            "Try again",
        ] {
            assert_shows(&texts, needle);
        }
        assert_eq!(summary_items(&summary())[8], ("MAX HR", "--".to_string()));
    }

    #[test]
    fn a_ride_that_does_not_read_says_why() {
        let mut screen = RideSummaryScreen {
            ride: Some(RideEntry {
                path: PathBuf::from("/rides/Broken.fit"),
                name: "Broken".into(),
                title: "Broken".into(),
                summary: Err("not a readable .fit: bad header".into()),
            }),
            ..Default::default()
        };
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Broken: not a readable .fit: bad header");
    }
}
