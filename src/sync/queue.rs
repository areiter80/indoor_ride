//! The upload queue: which rides go to which service, where each upload is, and what to do
//! next. Pure logic: time comes in as an argument, and nothing here touches the network or
//! files. The worker in `service.rs` does the requests and saves the queue.
//!
//! Each ride goes to each service at most once. An upload that may have gone through
//! before an error is tried again only through checks that find it: intervals.icu is asked
//! for the ride's `external_id` first, and Strava answers a second copy with "duplicate of
//! activity N".

use std::path::PathBuf;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use super::error::{Retry, Service, SyncError};
use super::strava::StravaUpload;

/// The most rides kept in the queue; the oldest finished ones go first.
const KEEP_RIDES: usize = 1000;
/// How long Strava may take to process an upload before the app stops checking.
const PROCESSING_LIMIT_MINUTES: i64 = 60;

/// Which services are on in settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Enabled {
    pub intervals: bool,
    pub strava: bool,
}

impl Enabled {
    pub fn on(self, service: Service) -> bool {
        match service {
            Service::Intervals => self.intervals,
            Service::Strava => self.strava,
        }
    }

    pub fn any(self) -> bool {
        self.intervals || self.strava
    }
}

/// One ride's uploads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RideUploads {
    /// The ride's `.fit` file.
    pub ride: PathBuf,
    /// The activity's name.
    pub title: String,
    pub started_at: DateTime<Utc>,
    /// The day the ride started on this computer's clock.
    pub local_date: NaiveDate,
    /// The intervals.icu planned workout this ride was, if any.
    #[serde(default)]
    pub paired_event_id: Option<i64>,
    /// None: not sent there.
    #[serde(default)]
    pub intervals: Option<Upload>,
    #[serde(default)]
    pub strava: Option<Upload>,
}

/// One upload of a ride to one service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Upload {
    pub state: UploadState,
    /// Tries that didn't work.
    #[serde(default)]
    pub attempts: u32,
    /// Why the last try didn't work.
    #[serde(default)]
    pub last_error: Option<String>,
}

/// Where an upload is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UploadState {
    /// To be tried at `at`.
    Waiting { at: DateTime<Utc> },
    /// Waiting for the rider to fix the setup (a key, the connection) or ask again.
    NeedsSetup,
    /// Strava is processing upload `id`; checked again at `at`.
    Processing {
        id: u64,
        since: DateTime<Utc>,
        at: DateTime<Utc>,
    },
    /// On the service as `activity`.
    Done {
        activity: String,
        /// It was there already: uploaded before, or by hand.
        already_there: bool,
        at: DateTime<Utc>,
    },
    /// Not tried again unless the rider asks.
    Failed,
}

impl Upload {
    fn waiting(at: DateTime<Utc>) -> Self {
        Self {
            state: UploadState::Waiting { at },
            attempts: 0,
            last_error: None,
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(self.state, UploadState::Done { .. })
    }

    /// When the worker should next do something with it, if it's waiting on time.
    fn due_at(&self) -> Option<DateTime<Utc>> {
        match self.state {
            UploadState::Waiting { at } | UploadState::Processing { at, .. } => Some(at),
            _ => None,
        }
    }
}

impl RideUploads {
    /// A ride saved just now, to go to each service that's on.
    pub fn new(
        ride: PathBuf,
        title: &str,
        started_at: DateTime<Utc>,
        local_date: NaiveDate,
        paired_event_id: Option<i64>,
        enabled: Enabled,
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            ride,
            title: title.to_string(),
            started_at,
            local_date,
            paired_event_id,
            intervals: enabled.intervals.then(|| Upload::waiting(now)),
            strava: enabled.strava.then(|| Upload::waiting(now)),
        }
    }

    /// The ride's id on the services: stable, from its start time.
    pub fn external_id(&self) -> String {
        format!("indoor-ride-{}", self.started_at.format("%Y%m%dT%H%M%SZ"))
    }

    pub fn upload(&self, service: Service) -> Option<&Upload> {
        match service {
            Service::Intervals => self.intervals.as_ref(),
            Service::Strava => self.strava.as_ref(),
        }
    }

    pub fn upload_mut(&mut self, service: Service) -> Option<&mut Upload> {
        match service {
            Service::Intervals => self.intervals.as_mut(),
            Service::Strava => self.strava.as_mut(),
        }
    }

    fn slot(&mut self, service: Service) -> &mut Option<Upload> {
        match service {
            Service::Intervals => &mut self.intervals,
            Service::Strava => &mut self.strava,
        }
    }

    /// Every upload it has is done.
    fn finished(&self) -> bool {
        [&self.intervals, &self.strava]
            .iter()
            .all(|u| u.as_ref().is_none_or(Upload::is_done))
    }

    /// Upload it now to each service that's on: ones not sent there yet, and ones waiting
    /// or failed (the rider asked). Done uploads stay done.
    pub fn try_again(&mut self, enabled: Enabled, now: DateTime<Utc>) {
        for service in [Service::Intervals, Service::Strava] {
            if !enabled.on(service) {
                continue;
            }
            let slot = self.slot(service);
            match slot {
                None => *slot = Some(Upload::waiting(now)),
                Some(upload) => match &mut upload.state {
                    UploadState::Done { .. } => {}
                    UploadState::Processing { at, .. } => *at = now,
                    state => *state = UploadState::Waiting { at: now },
                },
            }
        }
    }
}

/// Add a ride to the queue, or (if it's there) upload it again where it isn't done. The
/// oldest finished rides are dropped past `KEEP_RIDES`.
pub fn add(queue: &mut Vec<RideUploads>, ride: RideUploads, enabled: Enabled, now: DateTime<Utc>) {
    match queue.iter_mut().find(|r| r.ride == ride.ride) {
        Some(existing) => {
            if existing.paired_event_id.is_none() {
                existing.paired_event_id = ride.paired_event_id;
            }
            existing.try_again(enabled, now);
        }
        None => queue.push(ride),
    }
    while queue.len() > KEEP_RIDES {
        let Some(oldest) = queue
            .iter()
            .enumerate()
            .filter(|(_, r)| r.finished())
            .min_by_key(|(_, r)| r.started_at)
            .map(|(i, _)| i)
        else {
            break;
        };
        queue.remove(oldest);
    }
}

/// The upload to do now: the one waiting longest, on a service that's on.
pub fn next_due(
    queue: &[RideUploads],
    enabled: Enabled,
    now: DateTime<Utc>,
) -> Option<(usize, Service)> {
    let mut due: Vec<(DateTime<Utc>, usize, Service)> = Vec::new();
    for (index, ride) in queue.iter().enumerate() {
        for service in [Service::Intervals, Service::Strava] {
            if let Some(at) = ride
                .upload(service)
                .filter(|_| enabled.on(service))
                .and_then(Upload::due_at)
                .filter(|&at| at <= now)
            {
                due.push((at, index, service));
            }
        }
    }
    due.into_iter()
        .min_by_key(|&(at, index, service)| (at, service == Service::Strava, index))
        .map(|(_, index, service)| (index, service))
}

/// When the next upload is due, if any is waiting on time.
pub fn next_wake(queue: &[RideUploads], enabled: Enabled) -> Option<DateTime<Utc>> {
    queue
        .iter()
        .flat_map(|ride| {
            [Service::Intervals, Service::Strava]
                .into_iter()
                .filter(move |&s| enabled.on(s))
                .filter_map(move |s| ride.upload(s).and_then(Upload::due_at))
        })
        .min()
}

/// Whether any upload on a service that's on is due by `now` (an upload in progress, as
/// far as the rider is concerned).
pub fn due_now(queue: &[RideUploads], enabled: Enabled, now: DateTime<Utc>) -> bool {
    next_due(queue, enabled, now).is_some()
}

/// Uploads waiting for the rider's setup on `service` are tried again now: the rider has
/// changed the key, the connection or the settings.
pub fn setup_changed(queue: &mut [RideUploads], service: Service, now: DateTime<Utc>) {
    for ride in queue {
        if let Some(upload) = ride.upload_mut(service) {
            if upload.state == UploadState::NeedsSetup {
                upload.state = UploadState::Waiting { at: now };
            }
        }
    }
}

/// How long to wait after the `attempts`th failed try.
pub fn backoff(attempts: u32) -> Duration {
    let seconds = match attempts {
        0 | 1 => 30,
        2 => 60,
        3 => 120,
        4 => 300,
        5 => 600,
        _ => 900,
    };
    Duration::seconds(seconds)
}

/// A try that didn't work.
pub fn failed(upload: &mut Upload, error: &SyncError, now: DateTime<Utc>) {
    upload.attempts += 1;
    upload.last_error = Some(error.to_string());
    upload.state = match (error.retry(), &upload.state) {
        (Retry::Later(asked), state) => {
            let wait = backoff(upload.attempts);
            let wait = asked
                .and_then(|d| Duration::from_std(d).ok())
                .map_or(wait, |asked| asked.max(wait));
            match state {
                // Keep checking the upload Strava has, rather than sending it again.
                UploadState::Processing { id, since, .. } => UploadState::Processing {
                    id: *id,
                    since: *since,
                    at: now + wait,
                },
                _ => UploadState::Waiting { at: now + wait },
            }
        }
        (Retry::WhenFixed, _) => UploadState::NeedsSetup,
        (Retry::Never, _) => UploadState::Failed,
    };
}

/// The ride is on the service as `activity`.
pub fn done(upload: &mut Upload, activity: String, already_there: bool, now: DateTime<Utc>) {
    upload.state = UploadState::Done {
        activity,
        already_there,
        at: now,
    };
    upload.last_error = None;
}

/// What Strava said about an upload.
pub fn strava_answered(upload: &mut Upload, answer: StravaUpload, now: DateTime<Utc>) {
    match answer {
        StravaUpload::Ready(activity) => done(upload, activity.to_string(), false, now),
        StravaUpload::Duplicate(activity) => done(upload, activity.to_string(), true, now),
        StravaUpload::Failed(why) => {
            upload.attempts += 1;
            upload.last_error = Some(format!("Strava couldn't use the file: {why}"));
            upload.state = UploadState::Failed;
        }
        StravaUpload::Processing(id) => {
            let since = match upload.state {
                UploadState::Processing { since, .. } => since,
                _ => now,
            };
            let waited = now - since;
            if waited > Duration::minutes(PROCESSING_LIMIT_MINUTES) {
                upload.last_error = Some(
                    "Strava was still processing it after an hour; look for it on Strava"
                        .to_string(),
                );
                upload.state = UploadState::Failed;
                return;
            }
            // Strava asks for no more than one check a second; most take under two.
            let wait = if waited < Duration::minutes(1) {
                Duration::seconds(2)
            } else if waited < Duration::minutes(10) {
                Duration::seconds(15)
            } else {
                Duration::seconds(60)
            };
            upload.state = UploadState::Processing {
                id,
                since,
                at: now + wait,
            };
        }
    }
}

/// An upload as the screens show it.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    /// Being uploaded now.
    Uploading,
    /// Tried and didn't work; tried again at `at`.
    Retrying {
        at: DateTime<Utc>,
        why: String,
    },
    /// Strava has it and is making the activity.
    Processing,
    /// Waits for the rider: why.
    NeedsSetup(String),
    /// Won't be tried again unless the rider asks: why.
    Failed(String),
    Done {
        already_there: bool,
    },
    /// The service is off in settings and the upload isn't done.
    Off,
}

pub fn shown(upload: &Upload, on: bool, now: DateTime<Utc>) -> Shown {
    let why = || upload.last_error.clone().unwrap_or_default();
    match &upload.state {
        UploadState::Done { already_there, .. } => Shown::Done {
            already_there: *already_there,
        },
        _ if !on => Shown::Off,
        UploadState::Waiting { at } if *at > now && upload.attempts > 0 => Shown::Retrying {
            at: *at,
            why: why(),
        },
        UploadState::Waiting { .. } => Shown::Uploading,
        UploadState::Processing { .. } => Shown::Processing,
        UploadState::NeedsSetup => Shown::NeedsSetup(why()),
        UploadState::Failed => Shown::Failed(why()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::time::Duration as StdDuration;

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 15, 23, 47, 41).unwrap() + Duration::seconds(seconds)
    }

    const BOTH: Enabled = Enabled {
        intervals: true,
        strava: true,
    };

    fn ride(name: &str, started: i64, enabled: Enabled) -> RideUploads {
        RideUploads::new(
            PathBuf::from(format!("/rides/{name}.fit")),
            name,
            at(started),
            NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
            None,
            enabled,
            at(started + 600),
        )
    }

    #[test]
    fn a_new_ride_waits_for_each_service_that_is_on() {
        let ride = ride(
            "Sweet spot",
            0,
            Enabled {
                intervals: true,
                strava: false,
            },
        );
        assert_eq!(ride.external_id(), "indoor-ride-20261215T234741Z");
        assert_eq!(
            ride.intervals.as_ref().unwrap().state,
            UploadState::Waiting { at: at(600) }
        );
        assert_eq!(ride.strava, None);
    }

    #[test]
    fn the_oldest_due_upload_goes_first_and_only_on_services_that_are_on() {
        let mut queue = vec![ride("a", 0, BOTH), ride("b", -100, BOTH)];
        // b's uploads were due first; intervals.icu before Strava.
        assert_eq!(
            next_due(&queue, BOTH, at(600)),
            Some((1, Service::Intervals))
        );
        assert_eq!(next_due(&queue, BOTH, at(400)), None);
        let strava_only = Enabled {
            intervals: false,
            strava: true,
        };
        assert_eq!(
            next_due(&queue, strava_only, at(600)),
            Some((1, Service::Strava))
        );
        assert_eq!(next_wake(&queue, BOTH), Some(at(500)));
        assert_eq!(next_wake(&queue, Enabled::default()), None);
        assert!(due_now(&queue, BOTH, at(600)));

        done(
            queue[1].intervals.as_mut().unwrap(),
            "i1".into(),
            false,
            at(601),
        );
        assert_eq!(next_due(&queue, BOTH, at(601)), Some((1, Service::Strava)));
    }

    #[test]
    fn errors_wait_longer_each_time_and_setup_problems_wait_for_the_rider() {
        let mut upload = Upload::waiting(at(0));
        let offline = SyncError::Unreached(Service::Intervals, "no connection".into());
        failed(&mut upload, &offline, at(0));
        assert_eq!(upload.state, UploadState::Waiting { at: at(30) });
        failed(&mut upload, &offline, at(30));
        assert_eq!(upload.state, UploadState::Waiting { at: at(90) });
        for _ in 0..10 {
            failed(&mut upload, &offline, at(1000));
        }
        assert_eq!(upload.state, UploadState::Waiting { at: at(1900) });
        assert_eq!(upload.attempts, 12);
        assert_eq!(
            upload.last_error.as_deref(),
            Some("couldn't reach intervals.icu: no connection")
        );

        // A wait the service asks for counts when it's longer than the app's own.
        let busy = SyncError::RateLimited(Service::Intervals, Some(StdDuration::from_secs(370)));
        let mut fresh = Upload::waiting(at(0));
        failed(&mut fresh, &busy, at(0));
        assert_eq!(fresh.state, UploadState::Waiting { at: at(370) });
        failed(&mut upload, &busy, at(0));
        assert_eq!(upload.state, UploadState::Waiting { at: at(900) });

        failed(&mut upload, &SyncError::NoKey(Service::Intervals), at(0));
        assert_eq!(upload.state, UploadState::NeedsSetup);
        failed(
            &mut upload,
            &SyncError::Refused(Service::Intervals, "bad file".into()),
            at(0),
        );
        assert_eq!(upload.state, UploadState::Failed);
    }

    #[test]
    fn a_fixed_setup_retries_only_what_waited_for_it() {
        let mut queue = vec![ride("a", 0, BOTH), ride("b", 10, BOTH)];
        failed(
            queue[0].intervals.as_mut().unwrap(),
            &SyncError::NoKey(Service::Intervals),
            at(700),
        );
        failed(
            queue[1].intervals.as_mut().unwrap(),
            &SyncError::Refused(Service::Intervals, "no".into()),
            at(700),
        );
        failed(
            queue[0].strava.as_mut().unwrap(),
            &SyncError::NotConnected,
            at(700),
        );

        setup_changed(&mut queue, Service::Intervals, at(800));

        assert_eq!(
            queue[0].intervals.as_ref().unwrap().state,
            UploadState::Waiting { at: at(800) }
        );
        assert_eq!(
            queue[1].intervals.as_ref().unwrap().state,
            UploadState::Failed
        );
        assert_eq!(
            queue[0].strava.as_ref().unwrap().state,
            UploadState::NeedsSetup
        );
    }

    #[test]
    fn strava_processing_is_checked_until_ready_or_a_duplicate() {
        let mut upload = Upload::waiting(at(0));
        strava_answered(&mut upload, StravaUpload::Processing(7), at(0));
        assert_eq!(
            upload.state,
            UploadState::Processing {
                id: 7,
                since: at(0),
                at: at(2)
            }
        );
        strava_answered(&mut upload, StravaUpload::Processing(7), at(120));
        assert_eq!(
            upload.state,
            UploadState::Processing {
                id: 7,
                since: at(0),
                at: at(135)
            }
        );
        // A failed check keeps checking the same upload.
        failed(&mut upload, &SyncError::TimedOut(Service::Strava), at(140));
        assert!(matches!(
            upload.state,
            UploadState::Processing { id: 7, .. }
        ));

        let mut ready = upload.clone();
        strava_answered(&mut ready, StravaUpload::Ready(99), at(150));
        assert_eq!(
            ready.state,
            UploadState::Done {
                activity: "99".into(),
                already_there: false,
                at: at(150)
            }
        );
        let mut twice = upload.clone();
        strava_answered(&mut twice, StravaUpload::Duplicate(98), at(150));
        assert!(matches!(
            twice.state,
            UploadState::Done {
                already_there: true,
                ..
            }
        ));
        let mut slow = upload;
        strava_answered(&mut slow, StravaUpload::Processing(7), at(3700));
        assert_eq!(slow.state, UploadState::Failed);
    }

    #[test]
    fn asking_again_uploads_where_it_is_not_done_and_never_twice_where_it_is() {
        let mut queue = vec![ride(
            "a",
            0,
            Enabled {
                intervals: true,
                strava: false,
            },
        )];
        done(
            queue[0].intervals.as_mut().unwrap(),
            "i1".into(),
            false,
            at(700),
        );

        let again = ride("a", 0, BOTH);
        add(&mut queue, again, BOTH, at(900));

        assert_eq!(queue.len(), 1);
        assert!(queue[0].intervals.as_ref().unwrap().is_done());
        assert_eq!(
            queue[0].strava.as_ref().unwrap().state,
            UploadState::Waiting { at: at(900) }
        );
    }

    #[test]
    fn the_queue_reads_back_from_json() {
        let mut ride = ride("a", 0, BOTH);
        strava_answered(
            ride.strava.as_mut().unwrap(),
            StravaUpload::Processing(5),
            at(1),
        );
        failed(
            ride.intervals.as_mut().unwrap(),
            &SyncError::NoKey(Service::Intervals),
            at(1),
        );
        let text = serde_json::to_string(&vec![ride.clone()]).unwrap();
        let back: Vec<RideUploads> = serde_json::from_str(&text).unwrap();
        assert_eq!(back, vec![ride]);
    }

    #[test]
    fn what_the_screens_show() {
        let mut upload = Upload::waiting(at(0));
        assert_eq!(shown(&upload, true, at(0)), Shown::Uploading);
        assert_eq!(shown(&upload, false, at(0)), Shown::Off);
        failed(&mut upload, &SyncError::TimedOut(Service::Intervals), at(0));
        assert_eq!(
            shown(&upload, true, at(1)),
            Shown::Retrying {
                at: at(30),
                why: "intervals.icu didn't answer in time".into()
            }
        );
        done(&mut upload, "i1".into(), true, at(40));
        assert_eq!(
            shown(&upload, false, at(41)),
            Shown::Done {
                already_there: true
            }
        );
    }
}
