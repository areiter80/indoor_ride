//! intervals.icu's API (https://intervals.icu/api/v1/docs, checked 2026-12-15), with the
//! rider's personal API key: HTTP Basic with the user `API_KEY`, and athlete id `0` for
//! "the athlete the key belongs to".
//!
//! - Upload: `POST /api/v1/athlete/0/activities`, the `.fit` in the multipart field
//!   `file`, with `name`, `external_id` and `paired_event_id` in the query. 201 when a new
//!   activity was made, 200 when the file was already there (intervals.icu de-dupes by a
//!   hash of the file).
//! - Before uploading, the rides around the ride's day are listed
//!   (`GET .../activities?oldest&newest&fields=id,external_id`) and the upload is skipped
//!   if one has this ride's `external_id`, so an upload that went through before an error
//!   is never made twice.
//! - Today's planned workouts: `GET .../events?oldest&newest&category=WORKOUT`; one as a
//!   file: `GET .../events/{id}/download.mrc`.
//! - The fitness estimate: `GET .../wellness?oldest&newest&fields=id,sportInfo`, whose
//!   `sportInfo` holds an `eftp` per sport (the `Ride` one is used).
//! - A planned week: the week's events are listed (`GET .../events?oldest&newest&
//!   category=WORKOUT`, with their `external_id`), then the new ones are sent together to
//!   `POST .../events/bulk?upsert=false&upsertOnUid=false&updatePlanApplied=false`, each
//!   with its `.mrc` in `file_contents`. An event whose `external_id` is already on the
//!   calendar is left out, so sending the same week twice doesn't plan it twice.

use std::sync::Arc;

use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};

use super::error::{status_error, unreached, Service, SyncError};
use super::http::{Auth, Body, FilePart, Request, Response, Transport};
use super::{read_secret, RideUpload};
use crate::secrets::{Secret, SecretName, SecretStore};

/// The API, for the athlete the key belongs to.
pub const API: &str = "https://intervals.icu/api/v1/athlete/0";

const SERVICE: Service = Service::Intervals;

/// What an upload did.
#[derive(Debug, Clone, PartialEq)]
pub enum Uploaded {
    /// A new activity, with its id.
    New(String),
    /// The ride was already there (an earlier upload or the same file): its id, if given.
    AlreadyThere(Option<String>),
}

/// A workout planned on the rider's intervals.icu calendar.
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedWorkout {
    pub event_id: i64,
    pub name: String,
    /// The sport, e.g. `Ride` or `VirtualRide`, if set.
    pub sport: Option<String>,
    /// Its planned length, if intervals.icu knows it.
    pub seconds: Option<u32>,
}

impl PlannedWorkout {
    /// A ride, or a workout with no sport set. Runs and the like aren't for the trainer.
    pub fn is_ride(&self) -> bool {
        self.sport.as_deref().is_none_or(|s| s.contains("Ride"))
    }
}

/// A workout already on the rider's calendar, for the planner.
#[derive(Debug, Clone, PartialEq)]
pub struct CalendarWorkout {
    pub date: NaiveDate,
    pub name: String,
    pub sport: Option<String>,
    pub external_id: Option<String>,
}

impl CalendarWorkout {
    /// A ride, or a workout with no sport set.
    pub fn is_ride(&self) -> bool {
        self.sport.as_deref().is_none_or(|s| s.contains("Ride"))
    }
}

/// A workout to put on the rider's calendar.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NewWorkoutEvent {
    /// `YYYY-MM-DDT00:00:00`, the rider's day.
    pub start_date_local: String,
    pub category: String,
    #[serde(rename = "type")]
    pub sport: String,
    pub name: String,
    pub description: String,
    pub external_id: String,
    pub moving_time: u32,
    pub icu_training_load: u32,
    /// The workout as `.mrc` text (% of FTP).
    pub file_contents: String,
    pub filename: String,
}

impl NewWorkoutEvent {
    /// An indoor ride on `date`, its workout as `.mrc` text.
    pub fn ride(
        date: NaiveDate,
        name: &str,
        description: &str,
        external_id: String,
        seconds: u32,
        tss: u32,
        mrc: String,
    ) -> Self {
        Self {
            start_date_local: format!("{}T00:00:00", date.format("%Y-%m-%d")),
            category: "WORKOUT".to_string(),
            sport: "VirtualRide".to_string(),
            name: name.to_string(),
            description: description.to_string(),
            external_id,
            moving_time: seconds,
            icu_training_load: tss,
            file_contents: mrc,
            filename: format!("{}.mrc", safe_file_stem(name)),
        }
    }
}

/// A name with only the characters a file name can safely have.
fn safe_file_stem(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = stem.trim();
    if stem.is_empty() {
        "workout".to_string()
    } else {
        stem.to_string()
    }
}

/// intervals.icu, as the app uses it.
pub struct Intervals {
    transport: Arc<dyn Transport>,
    secrets: Arc<dyn SecretStore>,
}

impl Intervals {
    pub fn new(transport: Arc<dyn Transport>, secrets: Arc<dyn SecretStore>) -> Self {
        Self { transport, secrets }
    }

    async fn auth(&self) -> Result<Auth, SyncError> {
        let key = read_secret(&self.secrets, SecretName::IntervalsApiKey)
            .await?
            .ok_or(SyncError::NoKey(SERVICE))?;
        Ok(Auth::Basic {
            user: "API_KEY".to_string(),
            password: key,
        })
    }

    async fn send(&self, request: Request) -> Result<Response, SyncError> {
        let response = self
            .transport
            .send(request)
            .await
            .map_err(|why| unreached(SERVICE, why))?;
        if (200..300).contains(&response.status) {
            Ok(response)
        } else {
            Err(status_error(SERVICE, &response))
        }
    }

    /// Whether intervals.icu accepts the saved key.
    pub async fn check_key(&self) -> Result<(), SyncError> {
        let request = Request::get(format!("{API}/profile")).auth(self.auth().await?);
        self.send(request).await.map(|_| ())
    }

    /// The id of the activity with this `external_id`, looking a day either side of
    /// `local_date` (the rider's intervals.icu time zone may differ from this computer's).
    pub async fn find_ride(
        &self,
        external_id: &str,
        local_date: NaiveDate,
    ) -> Result<Option<String>, SyncError> {
        let oldest = local_date - Days::new(1);
        let newest = local_date + Days::new(1);
        let request = Request::get(format!("{API}/activities"))
            .query("oldest", oldest.format("%Y-%m-%d").to_string())
            .query("newest", newest.format("%Y-%m-%dT23:59:59").to_string())
            .query("fields", "id,external_id")
            .auth(self.auth().await?);
        let response = self.send(request).await?;
        #[derive(Deserialize)]
        struct Listed {
            id: Option<serde_json::Value>,
            external_id: Option<String>,
        }
        let listed: Vec<Listed> = parse(&response.body)?;
        Ok(listed
            .into_iter()
            .find(|a| a.external_id.as_deref() == Some(external_id))
            .map(|a| a.id.map(|id| id_text(&id)).unwrap_or_default()))
    }

    /// Upload the ride's `.fit`.
    pub async fn upload(&self, ride: &RideUpload) -> Result<Uploaded, SyncError> {
        let mut request = Request::post(format!("{API}/activities"))
            .query("name", ride.name.clone())
            .query("external_id", ride.external_id.clone());
        if let Some(event) = ride.paired_event_id {
            request = request.query("paired_event_id", event.to_string());
        }
        let request = request.auth(self.auth().await?).body(Body::Multipart {
            fields: Vec::new(),
            file: FilePart {
                field: "file".to_string(),
                file_name: ride.file_name.clone(),
                bytes: ride.fit.clone(),
            },
        });
        let response = self.send(request).await?;
        #[derive(Deserialize)]
        struct ActivityId {
            id: Option<serde_json::Value>,
        }
        #[derive(Deserialize)]
        struct UploadResponse {
            id: Option<serde_json::Value>,
            #[serde(default)]
            activities: Vec<ActivityId>,
        }
        let answer: UploadResponse = parse(&response.body)?;
        let id = answer
            .activities
            .into_iter()
            .find_map(|a| a.id)
            .or(answer.id)
            .map(|id| id_text(&id));
        match (response.status, id) {
            (201, Some(id)) => Ok(Uploaded::New(id)),
            (201, None) => Err(SyncError::Unreadable(
                SERVICE,
                "it said the ride was uploaded but gave no activity id".to_string(),
            )),
            (_, id) => Ok(Uploaded::AlreadyThere(id)),
        }
    }

    /// The workouts planned on `date` (the rider's day).
    pub async fn planned_workouts(
        &self,
        date: NaiveDate,
    ) -> Result<Vec<PlannedWorkout>, SyncError> {
        let day = date.format("%Y-%m-%d").to_string();
        let request = Request::get(format!("{API}/events"))
            .query("oldest", day.clone())
            .query("newest", day)
            .query("category", "WORKOUT")
            .auth(self.auth().await?);
        let response = self.send(request).await?;
        #[derive(Deserialize)]
        struct Event {
            id: i64,
            name: Option<String>,
            #[serde(rename = "type")]
            sport: Option<String>,
            moving_time: Option<u32>,
        }
        let events: Vec<Event> = parse(&response.body)?;
        Ok(events
            .into_iter()
            .map(|e| PlannedWorkout {
                event_id: e.id,
                name: e
                    .name
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| "Planned workout".to_string()),
                sport: e.sport,
                seconds: e.moving_time.filter(|&s| s > 0),
            })
            .collect())
    }

    /// A planned workout as an `.mrc` file (% of FTP).
    pub async fn download_workout(&self, event_id: i64) -> Result<Vec<u8>, SyncError> {
        let request =
            Request::get(format!("{API}/events/{event_id}/download.mrc")).auth(self.auth().await?);
        let response = self.send(request).await?;
        if response.body.is_empty() {
            return Err(SyncError::Refused(
                SERVICE,
                "the workout file came back empty".to_string(),
            ));
        }
        Ok(response.body)
    }
}

impl Intervals {
    /// intervals.icu's latest estimate of the rider's cycling FTP (eFTP), in watts,
    /// looking back two weeks from `today`. `None` if it has none.
    pub async fn eftp(&self, today: NaiveDate) -> Result<Option<f64>, SyncError> {
        let oldest = today.checked_sub_days(Days::new(14)).unwrap_or(today);
        let request = Request::get(format!("{API}/wellness"))
            .query("oldest", oldest.format("%Y-%m-%d").to_string())
            .query("newest", today.format("%Y-%m-%d").to_string())
            .query("fields", "id,sportInfo")
            .auth(self.auth().await?);
        let response = self.send(request).await?;
        #[derive(Deserialize)]
        struct Sport {
            #[serde(rename = "type")]
            sport: Option<String>,
            eftp: Option<f64>,
        }
        #[derive(Deserialize)]
        struct Day {
            id: Option<String>,
            #[serde(rename = "sportInfo", default)]
            sport_info: Option<Vec<Sport>>,
        }
        let mut days: Vec<Day> = parse(&response.body)?;
        // The newest day first; the ids are ISO dates.
        days.sort_by(|a, b| b.id.cmp(&a.id));
        Ok(days.into_iter().find_map(|day| {
            day.sport_info?
                .into_iter()
                .find(|s| s.sport.as_deref() == Some("Ride"))
                .and_then(|s| s.eftp)
                .filter(|w| w.is_finite() && *w > 0.0)
        }))
    }

    /// The workouts on the calendar from `first` to `last`, inclusive.
    pub async fn calendar_workouts(
        &self,
        first: NaiveDate,
        last: NaiveDate,
    ) -> Result<Vec<CalendarWorkout>, SyncError> {
        let request = Request::get(format!("{API}/events"))
            .query("oldest", first.format("%Y-%m-%d").to_string())
            .query("newest", last.format("%Y-%m-%d").to_string())
            .query("category", "WORKOUT")
            .auth(self.auth().await?);
        let response = self.send(request).await?;
        #[derive(Deserialize)]
        struct Event {
            name: Option<String>,
            #[serde(rename = "type")]
            sport: Option<String>,
            start_date_local: Option<String>,
            external_id: Option<String>,
        }
        let events: Vec<Event> = parse(&response.body)?;
        Ok(events
            .into_iter()
            .filter_map(|e| {
                let date = e
                    .start_date_local
                    .as_deref()
                    .and_then(|d| d.get(..10))
                    .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())?;
                Some(CalendarWorkout {
                    date,
                    name: e
                        .name
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or_else(|| "Planned workout".to_string()),
                    sport: e.sport,
                    external_id: e.external_id.filter(|id| !id.is_empty()),
                })
            })
            .collect())
    }

    /// Put these workouts on the calendar, leaving out any whose `external_id` is already
    /// there between `first` and `last`. Returns how many were added.
    pub async fn add_workouts(
        &self,
        first: NaiveDate,
        last: NaiveDate,
        events: &[NewWorkoutEvent],
    ) -> Result<usize, SyncError> {
        let there: Vec<String> = self
            .calendar_workouts(first, last)
            .await?
            .into_iter()
            .filter_map(|w| w.external_id)
            .collect();
        let new: Vec<&NewWorkoutEvent> = events
            .iter()
            .filter(|e| !there.contains(&e.external_id))
            .collect();
        if new.is_empty() {
            return Ok(0);
        }
        let body = serde_json::to_string(&new)
            .map_err(|e| SyncError::Unreadable(SERVICE, e.to_string()))?;
        let request = Request::post(format!("{API}/events/bulk"))
            .query("upsert", "false")
            .query("upsertOnUid", "false")
            .query("updatePlanApplied", "false")
            .auth(self.auth().await?)
            .body(Body::Json(body));
        self.send(request).await?;
        Ok(new.len())
    }
}

/// An intervals.icu key as pasted, trimmed, or why it can't be one.
pub fn check_api_key(pasted: &str) -> Result<Secret, String> {
    let key = pasted.trim();
    if key.is_empty() {
        return Err("Paste the key first.".to_string());
    }
    if key.starts_with("sk-ant-") {
        return Err("That's a Claude API key; paste the intervals.icu one here.".to_string());
    }
    if key.len() < 8 || !key.chars().all(|c| c.is_ascii_graphic()) {
        return Err(
            "That isn't an intervals.icu API key: copy the whole key, with no spaces.".to_string(),
        );
    }
    Ok(Secret::new(key))
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, SyncError> {
    serde_json::from_slice(body).map_err(|e| SyncError::Unreadable(SERVICE, e.to_string()))
}

/// An id that may come as a string ("i123") or a number.
fn id_text(id: &serde_json::Value) -> String {
    match id {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemorySecrets;
    use crate::sync::http::fake::{json, status, FakeTransport};
    use crate::sync::http::{Method, Unreached};

    fn intervals(answers: Vec<Result<Response, Unreached>>) -> (Intervals, Arc<FakeTransport>) {
        let transport = Arc::new(FakeTransport::answering(answers));
        let secrets = Arc::new(MemorySecrets::with(
            SecretName::IntervalsApiKey,
            "abc123key",
        ));
        (Intervals::new(transport.clone(), secrets), transport)
    }

    fn ride() -> RideUpload {
        RideUpload {
            name: "Sweet spot".to_string(),
            external_id: "indoor-ride-20261215T234741Z".to_string(),
            file_name: "2026-12-15 1747 Sweet spot.fit".to_string(),
            fit: vec![1, 2, 3],
            paired_event_id: Some(4242),
            local_date: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
        }
    }

    #[tokio::test]
    async fn an_upload_sends_the_file_name_and_external_id_with_the_key() {
        let (intervals, transport) = intervals(vec![status(
            201,
            r#"{"icu_athlete_id":"i1","id":"u9","activities":[{"icu_athlete_id":"i1","id":"i777"}]}"#,
        )]);

        let uploaded = intervals.upload(&ride()).await.unwrap();

        assert_eq!(uploaded, Uploaded::New("i777".to_string()));
        let sent = transport.requests();
        let request = &sent[0];
        assert_eq!(request.method, Method::Post);
        assert_eq!(
            request.url,
            "https://intervals.icu/api/v1/athlete/0/activities"
        );
        assert_eq!(request.query_value("name"), Some("Sweet spot"));
        assert_eq!(
            request.query_value("external_id"),
            Some("indoor-ride-20261215T234741Z")
        );
        assert_eq!(request.query_value("paired_event_id"), Some("4242"));
        assert_eq!(
            request.auth,
            Auth::Basic {
                user: "API_KEY".to_string(),
                password: Secret::new("abc123key")
            }
        );
        match &request.body {
            Body::Multipart { file, .. } => {
                assert_eq!(file.field, "file");
                assert_eq!(file.file_name, "2026-12-15 1747 Sweet spot.fit");
                assert_eq!(file.bytes, vec![1, 2, 3]);
            }
            other => panic!("not multipart: {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_file_already_there_is_not_an_error() {
        let (intervals, _) = intervals(vec![json(
            r#"{"icu_athlete_id":"i1","id":"u9","activities":[{"id":"i555"}]}"#,
        )]);
        assert_eq!(
            intervals.upload(&ride()).await.unwrap(),
            Uploaded::AlreadyThere(Some("i555".to_string()))
        );
    }

    #[tokio::test]
    async fn the_ride_is_found_by_external_id_a_day_either_side() {
        let (intervals, transport) = intervals(vec![json(
            r#"[{"id":"i1","external_id":"other"},{"id":"i2"},{"id":"i3","external_id":"indoor-ride-20261215T234741Z"}]"#,
        )]);

        let found = intervals
            .find_ride("indoor-ride-20261215T234741Z", ride().local_date)
            .await
            .unwrap();

        assert_eq!(found, Some("i3".to_string()));
        let request = &transport.requests()[0];
        assert_eq!(request.query_value("oldest"), Some("2026-12-14"));
        assert_eq!(request.query_value("newest"), Some("2026-12-16T23:59:59"));
        assert_eq!(request.query_value("fields"), Some("id,external_id"));
    }

    #[tokio::test]
    async fn no_key_saved_sends_nothing() {
        let transport = Arc::new(FakeTransport::default());
        let intervals = Intervals::new(transport.clone(), Arc::new(MemorySecrets::default()));
        assert_eq!(
            intervals.upload(&ride()).await,
            Err(SyncError::NoKey(Service::Intervals))
        );
        assert!(transport.requests().is_empty());
    }

    #[tokio::test]
    async fn a_refused_key_and_no_connection_are_told_apart() {
        let (intervals, _) = intervals(vec![
            status(401, r#"{"status":401,"error":"Unauthorized"}"#),
            Err(Unreached::Failed(
                "no connection to intervals.icu".to_string(),
            )),
        ]);
        assert_eq!(
            intervals.check_key().await,
            Err(SyncError::KeyRefused(Service::Intervals))
        );
        assert_eq!(
            intervals.check_key().await,
            Err(SyncError::Unreached(
                Service::Intervals,
                "no connection to intervals.icu".to_string()
            ))
        );
    }

    #[tokio::test]
    async fn todays_planned_workouts_and_one_as_an_mrc() {
        let (intervals, transport) = intervals(vec![
            json(
                r#"[{"id":101,"category":"WORKOUT","name":"Sweet Spot 3x15","type":"Ride","moving_time":3600},
                    {"id":102,"category":"WORKOUT","name":"Easy run","type":"Run"},
                    {"id":103,"category":"WORKOUT","name":""}]"#,
            ),
            json("[COURSE HEADER]\nMINUTES PERCENT\n[END COURSE HEADER]\n"),
        ]);
        let day = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();

        let planned = intervals.planned_workouts(day).await.unwrap();

        assert_eq!(planned.len(), 3);
        assert_eq!(planned[0].name, "Sweet Spot 3x15");
        assert_eq!(planned[0].seconds, Some(3600));
        assert!(planned[0].is_ride());
        assert!(!planned[1].is_ride());
        assert_eq!(planned[2].name, "Planned workout");
        assert!(planned[2].is_ride());
        let file = intervals.download_workout(101).await.unwrap();
        assert!(file.starts_with(b"[COURSE HEADER]"));

        let sent = transport.requests();
        assert_eq!(sent[0].url, format!("{API}/events"));
        assert_eq!(sent[0].query_value("oldest"), Some("2026-12-15"));
        assert_eq!(sent[0].query_value("newest"), Some("2026-12-15"));
        assert_eq!(sent[0].query_value("category"), Some("WORKOUT"));
        assert_eq!(sent[1].url, format!("{API}/events/101/download.mrc"));
    }

    #[tokio::test]
    async fn the_newest_ride_eftp_is_the_estimate() {
        let (intervals, transport) = intervals(vec![
            json(
                r#"[{"id":"2026-12-14","sportInfo":[{"type":"Ride","eftp":251.4}]},
                    {"id":"2026-12-16","sportInfo":[{"type":"Run","eftp":300.0},{"type":"Ride","eftp":256.2}]},
                    {"id":"2026-12-15"}]"#,
            ),
            json(r#"[{"id":"2026-12-16","sportInfo":[{"type":"Run","eftp":300.0}]}]"#),
        ]);
        let today = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();

        assert_eq!(intervals.eftp(today).await.unwrap(), Some(256.2));
        assert_eq!(intervals.eftp(today).await.unwrap(), None);

        let sent = transport.requests();
        assert_eq!(sent[0].url, format!("{API}/wellness"));
        assert_eq!(sent[0].query_value("oldest"), Some("2026-12-02"));
        assert_eq!(sent[0].query_value("newest"), Some("2026-12-16"));
        assert_eq!(sent[0].query_value("fields"), Some("id,sportInfo"));
    }

    #[tokio::test]
    async fn a_week_is_sent_once_with_its_files() {
        let monday = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let sunday = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        let event = |day: u32, id: &str| {
            NewWorkoutEvent::ride(
                NaiveDate::from_ymd_opt(2026, 12, day).unwrap(),
                "Sweet spot 3x10",
                "Planned by Indoor Ride",
                id.to_string(),
                3600,
                62,
                "[COURSE HEADER]\n".to_string(),
            )
        };
        let week = vec![
            event(22, "indoor-ride-plan-2026-12-22"),
            event(24, "indoor-ride-plan-2026-12-24"),
        ];
        let (intervals, transport) = intervals(vec![
            json(
                r#"[{"id":7,"name":"FasCat ride","type":"Ride","start_date_local":"2026-12-23T00:00:00"},
                    {"id":8,"name":"Sweet spot 3x10","type":"VirtualRide","start_date_local":"2026-12-24T00:00:00","external_id":"indoor-ride-plan-2026-12-24"}]"#,
            ),
            json("[]"),
        ]);

        let added = intervals.add_workouts(monday, sunday, &week).await.unwrap();

        assert_eq!(added, 1);
        let sent = transport.requests();
        assert_eq!(sent[0].query_value("oldest"), Some("2026-12-21"));
        assert_eq!(sent[0].query_value("newest"), Some("2026-12-27"));
        let bulk = &sent[1];
        assert_eq!(bulk.method, Method::Post);
        assert_eq!(bulk.url, format!("{API}/events/bulk"));
        assert_eq!(bulk.query_value("upsertOnUid"), Some("false"));
        assert_eq!(bulk.query_value("updatePlanApplied"), Some("false"));
        let Body::Json(text) = &bulk.body else {
            panic!("not JSON: {:?}", bulk.body);
        };
        let sent: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(sent.as_array().unwrap().len(), 1);
        assert_eq!(sent[0]["start_date_local"], "2026-12-22T00:00:00");
        assert_eq!(sent[0]["category"], "WORKOUT");
        assert_eq!(sent[0]["type"], "VirtualRide");
        assert_eq!(sent[0]["external_id"], "indoor-ride-plan-2026-12-22");
        assert_eq!(sent[0]["filename"], "Sweet spot 3x10.mrc");
        assert_eq!(sent[0]["moving_time"], 3600);
        assert_eq!(sent[0]["icu_training_load"], 62);
    }

    #[tokio::test]
    async fn a_week_already_there_sends_nothing() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let week = vec![NewWorkoutEvent::ride(
            day,
            "Endurance",
            "",
            "indoor-ride-plan-2026-12-22".to_string(),
            3600,
            45,
            String::new(),
        )];
        let (intervals, transport) = intervals(vec![json(
            r#"[{"id":8,"start_date_local":"2026-12-22T00:00:00","external_id":"indoor-ride-plan-2026-12-22"}]"#,
        )]);

        assert_eq!(intervals.add_workouts(day, day, &week).await.unwrap(), 0);
        assert_eq!(transport.requests().len(), 1);
    }

    #[test]
    fn a_pasted_key_is_checked_before_it_is_saved() {
        assert_eq!(
            check_api_key("  1l0nlqjq3j1obdhg08rz5rfhx \n").unwrap(),
            Secret::new("1l0nlqjq3j1obdhg08rz5rfhx")
        );
        assert!(check_api_key("").is_err());
        assert!(check_api_key("has space in it").is_err());
        assert!(check_api_key("sk-ant-api03-xyz").is_err());
    }
}
