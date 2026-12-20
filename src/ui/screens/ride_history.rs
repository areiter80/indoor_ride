//! The ride history: every ride in the data folder's `rides/`, newest first, with its
//! totals. Choosing one opens its summary.

use egui::{Align, RichText, ScrollArea, Ui};

use crate::storage::ride_history::RideEntry;
use crate::ui::format::clock;
use crate::ui::widgets::{arrow_keys_in_list, error_text, heading, table_row, Cell};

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
/// The columns between the ride's title and its uploads, all centred numbers.
const NUMBER_COLUMNS: [(&str, f32); 5] = [
    ("Time", 72.0),
    ("Avg W", 64.0),
    ("NP", 56.0),
    ("IF", 52.0),
    ("TSS", 52.0),
];
/// How a ride's start is shown.
const DATE: &str = "%a %-d %b %Y %H:%M";
/// Wide enough for "Wed 30 Dec 2026 18:05".
const DATE_WIDTH: f32 = 176.0;
/// The narrowest the title and uploads columns get; their text is cut short with "…".
const NARROWEST: f32 = 96.0;

/// The widths of the title and uploads columns in a table `total` points wide: what the
/// fixed columns leave, 60:40.
fn flexible_widths(total: f32, spacing: f32) -> (f32, f32) {
    let fixed: f32 = DATE_WIDTH
        + NUMBER_COLUMNS.iter().map(|(_, width)| width).sum::<f32>()
        + spacing * (NUMBER_COLUMNS.len() + 3) as f32;
    let rest = total - fixed;
    let uploads = (rest * 0.4).max(NARROWEST);
    ((rest - uploads).max(NARROWEST), uploads)
}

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
        let (title_width, uploads_width) = flexible_widths(ui.available_width(), spacing);
        let height = ui.spacing().interact_size.y;
        // Text columns line up on the left, number columns in the middle, headers too.
        let widths: Vec<(f32, bool)> = std::iter::once((DATE_WIDTH, true))
            .chain(std::iter::once((title_width, true)))
            .chain(NUMBER_COLUMNS.iter().map(|(_, width)| (*width, false)))
            .chain(std::iter::once((uploads_width, true)))
            .collect();
        let headers: Vec<&str> = std::iter::once("Date")
            .chain(std::iter::once("Ride"))
            .chain(NUMBER_COLUMNS.iter().map(|(title, _)| *title))
            .chain(std::iter::once("Uploads"))
            .collect();
        ui.horizontal(|ui| {
            for (title, &(width, left)) in headers.iter().zip(&widths) {
                let layout = if left {
                    egui::Layout::left_to_right(egui::Align::Center)
                } else {
                    egui::Layout::centered_and_justified(egui::Direction::LeftToRight)
                };
                ui.allocate_ui_with_layout(egui::vec2(width, height), layout, |ui| {
                    ui.set_min_size(egui::vec2(width, height));
                    ui.label(RichText::new(*title).strong());
                });
            }
        });
        ui.separator();
        // Every row is drawn, so the arrow keys can move past the ones in view. A row
        // opens on a click, Space or Enter; the arrows only move the focus.
        let ids: Vec<egui::Id> = self
            .rides
            .iter()
            .map(|ride| egui::Id::new(("ride row", &ride.path)))
            .collect();
        arrow_keys_in_list(ui, &ids);
        ScrollArea::vertical()
            .id_salt("ride history")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (index, ride) in self.rides.iter().enumerate() {
                    let uploads = self.uploads.get(index).map_or("", String::as_str);
                    let texts = row_cells(ride, uploads);
                    let spoken = row_name(&texts, &headers);
                    let cells = texts
                        .into_iter()
                        .zip(&widths)
                        .map(|(text, &(width, left))| {
                            Cell::new(text, width, if left { Align::Min } else { Align::Center })
                        })
                        .collect();
                    if table_row(ui, ids[index], false, cells, &spoken).clicked() {
                        action = Some(RideHistoryAction::Open(index));
                    }
                }
            });
        action
    }
}

/// What a screen reader says for a row: each cell after its column's header, the title
/// first.
fn row_name(cells: &[RichText], headers: &[&str]) -> String {
    let text: Vec<&str> = cells.iter().map(RichText::text).collect();
    let mut spoken = text.get(1).copied().unwrap_or_default().to_string();
    for (header, cell) in headers.iter().zip(&text) {
        if *header != "Ride" && !cell.is_empty() {
            spoken.push_str(&format!(", {header} {cell}"));
        }
    }
    spoken
}

/// A row's text: date, title, time, average power, NP, IF, TSS and `uploads`. A ride
/// that can't be read says so in place of its numbers, dated from its file name; opening
/// it shows the reason.
pub fn row_cells(ride: &RideEntry, uploads: &str) -> Vec<RichText> {
    let Ok(summary) = &ride.summary else {
        let date = ride
            .named_start()
            .map_or_else(|| "--".to_string(), |at| at.format(DATE).to_string());
        let mut cells = vec![
            RichText::new(date),
            RichText::new(format!(
                "{}: can't be read (open it to see why)",
                ride.title
            )),
        ];
        cells.extend(NUMBER_COLUMNS.iter().map(|_| RichText::new("")));
        cells.push(RichText::new(uploads));
        return cells;
    };
    let dash = || "--".to_string();
    vec![
        RichText::new(
            summary
                .started_at
                .map_or_else(|| "--".to_string(), |at| at.format(DATE).to_string()),
        ),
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

    #[test]
    fn the_table_fits_the_narrowest_window() {
        // An 800-point window leaves 768 for the table.
        let (title, uploads) = flexible_widths(768.0, 8.0);
        assert!(title >= NARROWEST && uploads >= NARROWEST);
        let total = DATE_WIDTH
            + NUMBER_COLUMNS.iter().map(|c| c.1).sum::<f32>()
            + title
            + uploads
            + 8.0 * 8.0;
        assert!(total <= 768.0, "{total}");
        // A wide window gives the title most of the room.
        let (title, uploads) = flexible_widths(1248.0, 8.0);
        assert!(title > uploads && uploads > NARROWEST);
    }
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
    fn tab_down_and_enter_open_a_ride() {
        let mut screen = RideHistoryScreen {
            rides: vec![entry("Sweet spot", 14, 225), entry("Recovery", 13, 125)],
            error: None,
            uploads: Vec::new(),
        };
        let rows: Vec<egui::Id> = screen
            .rides
            .iter()
            .map(|ride| egui::Id::new(("ride row", &ride.path)))
            .collect();
        let ctx = egui::Context::default();
        crate::ui::theme::install(&ctx);
        let mut frame = |key: Option<egui::Key>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                events: key
                    .map(|key| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    })
                    .into_iter()
                    .collect(),
                ..Default::default()
            };
            let mut action = None;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| action = screen.show(ui));
            });
            let focused = ctx.memory(|m| m.focused());
            (action, focused)
        };
        frame(None);
        let mut on_row = false;
        for _ in 0..10 {
            let (action, focused) = frame(Some(egui::Key::Tab));
            assert!(action.is_none(), "Tab opened {action:?}");
            if focused == Some(rows[0]) {
                on_row = true;
                break;
            }
        }
        assert!(on_row, "Tab never reached the first ride");
        frame(Some(egui::Key::ArrowDown));
        assert_eq!(frame(None).1, Some(rows[1]));
        let (action, _) = frame(Some(egui::Key::Enter));
        assert_eq!(action, Some(RideHistoryAction::Open(1)));
    }

    #[test]
    fn a_screen_reader_hears_the_title_then_each_column() {
        let ride = entry("Sweet spot", 14, 225);
        let cells = row_cells(&ride, "intervals.icu ok");
        let headers = ["Date", "Ride", "Time", "Avg", "NP", "IF", "TSS", "Uploads"];
        let spoken = row_name(&cells, &headers);
        assert!(
            spoken.starts_with("Sweet spot, Date Mon 14 Dec 2026"),
            "{spoken}"
        );
        assert!(spoken.ends_with(", Uploads intervals.icu ok"), "{spoken}");
        assert!(!spoken.contains("Ride Sweet spot"), "{spoken}");
    }

    #[test]
    fn rides_are_listed_with_their_numbers() {
        let mut screen = RideHistoryScreen {
            rides: vec![
                entry("Sweet spot", 14, 225),
                entry("Recovery", 13, 125),
                RideEntry {
                    path: PathBuf::from("/rides/2026-12-12 0715 Broken.fit"),
                    name: "2026-12-12 0715 Broken".into(),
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
            "Broken: can't be read (open it to see why)",
            "Sat 12 Dec 2026 07:15",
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
