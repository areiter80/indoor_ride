//! A ride's uploads as text, for the ride's end screen, its summary and the history.

use chrono::{DateTime, Utc};
use egui::{RichText, Ui};

use crate::sync::queue::{Enabled, Shown};
use crate::sync::service::RideStatus;
use crate::sync::Service;
use crate::ui::widgets::live;

/// How a line should look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Good,
    Problem,
}

/// One service's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadLine {
    pub text: String,
    pub tone: Tone,
}

/// The ride's lines, one per service it was sent to, as of `now`.
pub fn upload_lines(status: &RideStatus, now: DateTime<Utc>) -> Vec<UploadLine> {
    [
        (Service::Intervals, &status.intervals),
        (Service::Strava, &status.strava),
    ]
    .into_iter()
    .filter_map(|(service, shown)| shown.as_ref().map(|shown| line(service, shown, now)))
    .collect()
}

fn line(service: Service, shown: &Shown, now: DateTime<Utc>) -> UploadLine {
    let (text, tone) = match shown {
        Shown::Uploading => ("uploading…".to_string(), Tone::Normal),
        Shown::Processing => (
            "uploaded; Strava is making the activity…".to_string(),
            Tone::Normal,
        ),
        Shown::Retrying { at, why } => (
            format!(
                "not uploaded yet ({why}); trying again {}",
                in_time(*at, now)
            ),
            Tone::Normal,
        ),
        Shown::NeedsSetup(why) => (format!("waiting: {why}"), Tone::Problem),
        Shown::Failed(why) => (format!("not uploaded: {why}"), Tone::Problem),
        Shown::Done {
            already_there: false,
        } => ("uploaded".to_string(), Tone::Good),
        Shown::Done {
            already_there: true,
        } => ("already there".to_string(), Tone::Good),
        Shown::Off => (
            "waiting: it's off on the Uploads screen".to_string(),
            Tone::Normal,
        ),
    };
    UploadLine {
        text: format!("{service}: {text}"),
        tone,
    }
}

/// "in 2 minutes", "in 30 seconds", "now".
fn in_time(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let seconds = (at - now).num_seconds();
    match seconds {
        ..=0 => "now".to_string(),
        1 => "in 1 second".to_string(),
        2..=89 => format!("in {seconds} seconds"),
        _ => format!("in {} minutes", (seconds + 30) / 60),
    }
}

/// The ride's uploads in a few words, for a history row: "intervals.icu ok, Strava
/// failed". Empty if it was never sent anywhere.
pub fn short(status: Option<&RideStatus>) -> String {
    let Some(status) = status else {
        return String::new();
    };
    [
        ("intervals.icu", &status.intervals),
        ("Strava", &status.strava),
    ]
    .into_iter()
    .filter_map(|(name, shown)| {
        let word = match shown.as_ref()? {
            Shown::Done { .. } => "ok",
            Shown::Uploading | Shown::Processing => "sending",
            Shown::Retrying { .. } => "retrying",
            Shown::NeedsSetup(_) | Shown::Off => "waiting",
            Shown::Failed(_) => "failed",
        };
        Some(format!("{name} {word}"))
    })
    .collect::<Vec<_>>()
    .join(", ")
}

/// The summary's upload button: "Upload now" where a service that's on never had the ride,
/// "Try again" where an upload stopped; none while everything's done or under way.
pub fn upload_button(status: Option<&RideStatus>, enabled: Enabled) -> Option<&'static str> {
    let mut label = None;
    for service in [Service::Intervals, Service::Strava] {
        if !enabled.on(service) {
            continue;
        }
        let shown = status.and_then(|s| match service {
            Service::Intervals => s.intervals.as_ref(),
            Service::Strava => s.strava.as_ref(),
        });
        match shown {
            None => return Some("Upload now"),
            Some(Shown::Done { .. } | Shown::Uploading | Shown::Processing) => {}
            Some(_) => label = Some("Try again"),
        }
    }
    label
}

/// Draw the lines at `size`.
pub fn show_lines(ui: &mut Ui, lines: &[UploadLine], size: f32) {
    for line in lines {
        let colour = match line.tone {
            Tone::Normal => ui.visuals().text_color(),
            Tone::Good => crate::ui::theme::success_color(ui.visuals()),
            Tone::Problem => ui.visuals().error_fg_color,
        };
        let shown = ui.label(RichText::new(&line.text).size(size).color(colour));
        live(&shown, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 15, 18, 0, 0).unwrap()
    }

    #[test]
    fn each_service_gets_a_line_saying_where_its_upload_is() {
        let status = RideStatus {
            intervals: Some(Shown::Done {
                already_there: false,
            }),
            strava: Some(Shown::Retrying {
                at: now() + Duration::seconds(125),
                why: "couldn't reach Strava: no connection".to_string(),
            }),
        };
        assert_eq!(
            upload_lines(&status, now()),
            vec![
                UploadLine {
                    text: "intervals.icu: uploaded".to_string(),
                    tone: Tone::Good
                },
                UploadLine {
                    text: "Strava: not uploaded yet (couldn't reach Strava: no connection); \
                           trying again in 2 minutes"
                        .to_string(),
                    tone: Tone::Normal
                },
            ]
        );
        assert_eq!(short(Some(&status)), "intervals.icu ok, Strava retrying");
        assert_eq!(short(None), "");

        let only_strava = RideStatus {
            intervals: None,
            strava: Some(Shown::Failed("bad file".to_string())),
        };
        let lines = upload_lines(&only_strava, now());
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Strava: not uploaded: bad file");
        assert_eq!(lines[0].tone, Tone::Problem);
    }

    #[test]
    fn the_button_offers_an_upload_only_where_one_is_missing_or_stopped() {
        let both = Enabled {
            intervals: true,
            strava: true,
        };
        let done = Some(Shown::Done {
            already_there: false,
        });
        assert_eq!(upload_button(None, both), Some("Upload now"));
        assert_eq!(upload_button(None, Enabled::default()), None);
        let intervals_done = RideStatus {
            intervals: done.clone(),
            strava: None,
        };
        assert_eq!(
            upload_button(Some(&intervals_done), both),
            Some("Upload now")
        );
        let strava_off = Enabled {
            intervals: true,
            strava: false,
        };
        assert_eq!(upload_button(Some(&intervals_done), strava_off), None);
        let strava_failed = RideStatus {
            intervals: done.clone(),
            strava: Some(Shown::Failed("bad file".to_string())),
        };
        assert_eq!(upload_button(Some(&strava_failed), both), Some("Try again"));
        let under_way = RideStatus {
            intervals: Some(Shown::Uploading),
            strava: Some(Shown::Processing),
        };
        assert_eq!(upload_button(Some(&under_way), both), None);
    }

    #[test]
    fn waits_are_said_in_seconds_then_minutes() {
        assert_eq!(in_time(now(), now()), "now");
        assert_eq!(
            in_time(now() + Duration::seconds(30), now()),
            "in 30 seconds"
        );
        assert_eq!(
            in_time(now() + Duration::seconds(900), now()),
            "in 15 minutes"
        );
    }

    #[test]
    fn the_lines_draw_with_the_default_fonts() {
        let lines = upload_lines(
            &RideStatus {
                intervals: Some(Shown::Uploading),
                strava: Some(Shown::Processing),
            },
            now(),
        );
        let texts = crate::ui::render_check::painted_text(|ui| show_lines(ui, &lines, 16.0));
        crate::ui::render_check::assert_shows(&texts, "intervals.icu: uploading…");
        crate::ui::render_check::assert_shows(&texts, "Strava is making the activity…");
    }
}
