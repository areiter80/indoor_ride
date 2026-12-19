//! The ride history: every ride in the data folder's `rides/`, newest first, with its
//! totals. Choosing one opens its summary.

use egui::{Button, RichText, ScrollArea, Ui};

use crate::storage::ride_history::RideEntry;
use crate::ui::format::clock;
use crate::ui::widgets::{error_text, heading};

/// What the rider asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RideHistoryAction {
    Home,
    Refresh,
    OpenFolder,
    /// Show the summary of `rides[i]`.
    Open(usize),
}

/// The columns besides the ride's title: title and width.
const COLUMNS: [(&str, f32); 7] = [
    ("Date", 150.0),
    ("Time", 80.0),
    ("Avg W", 70.0),
    ("NP", 70.0),
    ("IF", 60.0),
    ("TSS", 60.0),
    ("Uploads", 200.0),
];

/// The ride history screen.
#[derive(Debug, Default)]
pub struct RideHistoryScreen {
    /// Newest first.
    pub rides: Vec<RideEntry>,
    /// Why the rides couldn't be listed.
    pub error: Option<String>,
    /// Each ride's uploads in a few words, in the same order; set by the app.
    pub uploads: Vec<String>,
}

impl RideHistoryScreen {
    pub fn show(&mut self, ui: &mut Ui) -> Option<RideHistoryAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            if ui.button("⬅ Back").clicked() {
                action = Some(RideHistoryAction::Home);
            }
            heading(ui, "Ride history");
            if ui.button("Open folder").clicked() {
                action = Some(RideHistoryAction::OpenFolder);
            }
            if ui.button("Refresh").clicked() {
                action = Some(RideHistoryAction::Refresh);
            }
        });
        ui.add_space(8.0);
        if let Some(error) = &self.error {
            ui.label(error_text(ui, error));
            return action;
        }
        if self.rides.is_empty() {
            ui.label("No rides yet. Finished rides are saved in the data folder's rides/.");
            return action;
        }
        ui.label(RichText::new(format!("{} rides", self.rides.len())).weak());

        let spacing = ui.spacing().item_spacing.x;
        let fixed: f32 = COLUMNS.iter().map(|(_, width)| width + spacing).sum();
        let title_width = (ui.available_width() - fixed).max(120.0);
        let height = ui.spacing().interact_size.y;
        ui.horizontal(|ui| {
            let (date, rest) = COLUMNS.split_first().expect("columns");
            ui.add_sized(
                [date.1, height],
                egui::Label::new(RichText::new(date.0).strong()),
            );
            // Left-aligned, like the titles under it.
            ui.allocate_ui_with_layout(
                egui::vec2(title_width, height),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_size(egui::vec2(title_width, height));
                    ui.label(RichText::new("Ride").strong());
                },
            );
            for (title, width) in rest {
                ui.add_sized(
                    [*width, height],
                    egui::Label::new(RichText::new(*title).strong()),
                );
            }
        });
        ui.separator();
        ScrollArea::vertical()
            .id_salt("ride history")
            .auto_shrink([false, false])
            .show_rows(ui, height, self.rides.len(), |ui, range| {
                for index in range {
                    let uploads = self.uploads.get(index).map_or("", String::as_str);
                    let cells = row_cells(&self.rides[index], uploads);
                    let mut clicked = false;
                    ui.horizontal(|ui| {
                        let widths = std::iter::once(COLUMNS[0].1)
                            .chain(std::iter::once(title_width))
                            .chain(COLUMNS[1..].iter().map(|(_, width)| *width));
                        for (i, (text, width)) in cells.into_iter().zip(widths).enumerate() {
                            let mut cell = Button::new(text).frame(false).truncate();
                            if i == 1 {
                                cell = cell.right_text("");
                            }
                            clicked |= ui.add_sized([width, height], cell).clicked();
                        }
                    });
                    if clicked {
                        action = Some(RideHistoryAction::Open(index));
                    }
                }
            });
        action
    }
}

/// A row's text: date, title, time, average power, NP, IF, TSS and `uploads`. A ride
/// that can't be read shows why in place of its numbers.
pub fn row_cells(ride: &RideEntry, uploads: &str) -> Vec<RichText> {
    let Ok(summary) = &ride.summary else {
        let error = ride.summary.as_ref().err().cloned().unwrap_or_default();
        let mut cells = vec![
            RichText::new("?"),
            RichText::new(format!("{}: {error}", ride.title)),
        ];
        cells.extend((2..COLUMNS.len()).map(|_| RichText::new("")));
        cells.push(RichText::new(uploads));
        return cells;
    };
    let dash = || "--".to_string();
    vec![
        RichText::new(summary.started_at.map_or_else(
            || "?".to_string(),
            |at| at.format("%a %-d %b %Y %H:%M").to_string(),
        )),
        RichText::new(&ride.title),
        RichText::new(clock(summary.timer_seconds)),
        RichText::new(summary.avg_power.map_or_else(dash, |w| w.to_string())),
        RichText::new(
            summary
                .normalized_power
                .map_or_else(dash, |w| w.to_string()),
        ),
        RichText::new(
            summary
                .intensity_factor()
                .map_or_else(dash, |f| format!("{f:.2}")),
        ),
        RichText::new(summary.tss().map_or_else(dash, |t| format!("{t:.0}"))),
        RichText::new(uploads),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::fit_summary::RideSummary;
    use crate::ui::render_check::{assert_shows, painted_text};
    use chrono::{Local, TimeZone};
    use std::path::PathBuf;

    fn entry(title: &str, day: u32, np: u16) -> RideEntry {
        RideEntry {
            path: PathBuf::from(format!("/rides/{title}.fit")),
            name: title.to_string(),
            title: title.to_string(),
            summary: Ok(RideSummary {
                started_at: Some(Local.with_ymd_and_hms(2026, 12, day, 18, 0, 0).unwrap()),
                timer_seconds: 3600,
                elapsed_seconds: 3600,
                distance_meters: 0.0,
                avg_power: Some(np - 10),
                max_power: None,
                normalized_power: Some(np),
                avg_heart_rate: None,
                max_heart_rate: None,
                avg_cadence: None,
                calories: None,
                ftp_watts: Some(250),
                laps: 1,
            }),
        }
    }

    #[test]
    fn rides_are_listed_with_their_numbers() {
        let mut screen = RideHistoryScreen {
            rides: vec![
                entry("Sweet spot", 14, 225),
                entry("Recovery", 13, 125),
                RideEntry {
                    path: PathBuf::from("/rides/Broken.fit"),
                    name: "Broken".into(),
                    title: "Broken".into(),
                    summary: Err("not a readable .fit".into()),
                },
            ],
            error: None,
            uploads: vec!["intervals.icu ok, Strava sending".to_string()],
        };
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        for needle in [
            "Ride history",
            "3 rides",
            "Date",
            "TSS",
            "Mon 14 Dec 2026 18:00",
            "Sweet spot",
            "1:00:00",
            "215",
            "0.90",
            "81",
            "Recovery",
            "0.50",
            "25",
            "Broken: not a readable .fit",
            "Uploads",
            "intervals.icu ok, Strava sending",
        ] {
            assert_shows(&texts, needle);
        }
    }

    #[test]
    fn no_rides_and_a_listing_error_say_so() {
        let mut screen = RideHistoryScreen::default();
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "No rides yet.");

        screen.error = Some("Could not list /rides: permission denied".into());
        let texts = painted_text(|ui| {
            screen.show(ui);
        });
        assert_shows(&texts, "Could not list /rides: permission denied");
    }
}
