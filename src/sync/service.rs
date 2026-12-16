//! The sync service: one worker task that uploads each saved ride to each service that's
//! on, one request at a time, saving the queue after every step so uploads carry on after
//! a restart; and the requests the Uploads and Workouts screens make (keys, the Strava
//! connection, today's planned workouts), each as a [`Job`] the screen polls.
//!
//! Nothing is sent to a service while its switch is off, except Disconnect, which only
//! asks Strava to forget the app's access.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use tokio::runtime::Handle;
use tokio::sync::Notify;
use uuid::Uuid;

use super::error::{Service, SyncError};
use super::http::{Https, Transport};
use super::intervals::{CalendarWorkout, Intervals, NewWorkoutEvent, PlannedWorkout, Uploaded};
use super::oauth::Callback;
use super::queue::{self, Enabled, RideUploads, Shown, Upload, UploadState};
use super::strava::{Strava, StravaUpload};
use super::{read_secret, write_secret, Job, RideUpload};
use crate::secrets::{Keychain, NoKeychain, Secret, SecretName, SecretStore};
use crate::storage::settings::Settings;
use crate::storage::uploads::{load_uploads, read_ride_for_upload, save_uploads, uploads_path};

/// The time now; passed in so tests can set it.
pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

/// How long the rider has to allow the app on Strava's page.
const CONNECT_WAIT: StdDuration = StdDuration::from_secs(5 * 60);
/// The worker looks at the clock at least this often, in case the computer slept.
const LONGEST_SLEEP: StdDuration = StdDuration::from_secs(60);
/// While an upload is due within this long, screens showing it should keep redrawing.
const SOON: i64 = 60;

/// Where one ride's uploads are, as the screens show them. None: not sent there.
#[derive(Debug, Clone, PartialEq)]
pub struct RideStatus {
    pub intervals: Option<Shown>,
    pub strava: Option<Shown>,
}

/// Which secrets are saved, for the Uploads screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Saved {
    pub intervals_key: bool,
    pub strava_secret: bool,
    pub strava_connected: bool,
}

/// What intervals.icu said about a key the rider saved.
#[derive(Debug, Clone, PartialEq)]
pub enum KeyCheck {
    /// It works.
    Accepted,
    /// intervals.icu refused it; it wasn't kept.
    Refused,
    /// Saved, but not checked: why.
    NotChecked(String),
}

/// The sync service. Cheap to share: clones use the same worker.
#[derive(Clone)]
pub struct SyncService {
    runtime: Handle,
    shared: Arc<Shared>,
}

struct Shared {
    transport: Arc<dyn Transport>,
    secrets: Arc<dyn SecretStore>,
    clock: Clock,
    file: PathBuf,
    state: Mutex<State>,
    /// Held while the queue file is written, so writes land in order.
    saving: Mutex<()>,
    wake: Notify,
}

struct State {
    rides: Vec<RideUploads>,
    enabled: Enabled,
    client_id: Option<u64>,
    /// The upload being done now.
    working: Option<(PathBuf, Service)>,
    /// The queue file couldn't be read or saved.
    problem: Option<String>,
}

/// One upload for the worker to do.
struct Step {
    ride: RideUploads,
    service: Service,
    upload: Upload,
    client_id: Option<u64>,
}

impl SyncService {
    /// Start the service with the real keychain and HTTPS, keeping the queue in
    /// `app_data`.
    pub fn start(app_data: &Path, settings: &Settings, runtime: Handle) -> Result<Self, String> {
        let secrets: Arc<dyn SecretStore> = match Keychain::open() {
            Ok(keychain) => Arc::new(keychain),
            Err(e) => {
                tracing::warn!("No keychain for upload keys: {e}");
                Arc::new(NoKeychain(e))
            }
        };
        let transport = Arc::new(Https::new()?);
        let clock: Clock = Arc::new(Utc::now);
        Ok(Self::with_parts(
            uploads_path(app_data),
            settings,
            transport,
            secrets,
            clock,
            runtime,
        ))
    }

    /// Start the service with these parts (tests pass fakes).
    pub fn with_parts(
        file: PathBuf,
        settings: &Settings,
        transport: Arc<dyn Transport>,
        secrets: Arc<dyn SecretStore>,
        clock: Clock,
        runtime: Handle,
    ) -> Self {
        let loaded = load_uploads::<RideUploads>(&file);
        if let Some(problem) = &loaded.problem {
            tracing::warn!("{problem}");
        }
        let shared = Arc::new(Shared {
            transport,
            secrets,
            clock,
            file,
            state: Mutex::new(State {
                rides: loaded.rides,
                enabled: enabled(settings),
                client_id: settings.strava.client_id,
                working: None,
                problem: loaded.problem,
            }),
            saving: Mutex::new(()),
            wake: Notify::new(),
        });
        runtime.spawn(run(Arc::clone(&shared)));
        Self { runtime, shared }
    }

    /// The settings changed: services on or off, the Strava Client ID. Uploads waiting
    /// for setup on a service that's on are tried again.
    pub fn set_settings(&self, settings: &Settings) {
        let enabled = enabled(settings);
        let now = self.shared.now();
        {
            let mut state = self.shared.lock();
            state.enabled = enabled;
            state.client_id = settings.strava.client_id;
            for service in [Service::Intervals, Service::Strava] {
                if enabled.on(service) {
                    queue::setup_changed(&mut state.rides, service, now);
                }
            }
        }
        self.shared.changed();
    }

    /// Which services are on.
    pub fn enabled(&self) -> Enabled {
        self.shared.lock().enabled
    }

    /// Upload a ride to each service that's on: a ride saved just now, or (from History)
    /// one to upload again where it isn't done. Does nothing while both are off.
    pub fn upload_ride(
        &self,
        ride: &Path,
        title: &str,
        started_at: DateTime<Utc>,
        local_date: NaiveDate,
        paired_event_id: Option<i64>,
    ) {
        let now = self.shared.now();
        {
            let mut state = self.shared.lock();
            let enabled = state.enabled;
            if !enabled.any() {
                return;
            }
            let entry = RideUploads::new(
                ride.to_path_buf(),
                title,
                started_at,
                local_date,
                paired_event_id,
                enabled,
                now,
            );
            queue::add(&mut state.rides, entry, enabled, now);
        }
        tracing::info!("Upload queued: {}", ride.display());
        self.shared.changed();
    }

    /// Where a ride's uploads are, if it was ever queued.
    pub fn status(&self, ride: &Path) -> Option<RideStatus> {
        let now = self.shared.now();
        let state = self.shared.lock();
        let entry = state.rides.iter().find(|r| r.ride == ride)?;
        Some(status_of(&state, entry, now))
    }

    /// Every queued ride's uploads, by ride file.
    pub fn statuses(&self) -> HashMap<PathBuf, RideStatus> {
        let now = self.shared.now();
        let state = self.shared.lock();
        state
            .rides
            .iter()
            .map(|entry| (entry.ride.clone(), status_of(&state, entry, now)))
            .collect()
    }

    /// An upload is being done or is due now.
    pub fn busy(&self) -> bool {
        let now = self.shared.now();
        let state = self.shared.lock();
        state.working.is_some() || queue::due_now(&state.rides, state.enabled, now)
    }

    /// Something will change soon (screens showing uploads should keep redrawing).
    pub fn active(&self) -> bool {
        let now = self.shared.now();
        let state = self.shared.lock();
        state.working.is_some()
            || queue::next_wake(&state.rides, state.enabled)
                .is_some_and(|at| at - now < Duration::seconds(SOON))
    }

    /// Wait up to `timeout` for the uploads due now to finish (when the app closes).
    /// Returns whether they did. Blocks: don't call it from the runtime's threads.
    pub fn wait_idle(&self, timeout: StdDuration) -> bool {
        let until = Instant::now() + timeout;
        loop {
            if !self.busy() {
                return true;
            }
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(StdDuration::from_millis(100));
        }
    }

    /// A problem with the queue file, for the Uploads screen.
    pub fn problem(&self) -> Option<String> {
        self.shared.lock().problem.clone()
    }

    /// Which secrets are saved. Reads the keychain, which may ask the rider first.
    pub fn saved(&self) -> Job<Saved> {
        let secrets = Arc::clone(&self.shared.secrets);
        self.spawn(async move {
            Ok(Saved {
                intervals_key: read_secret(&secrets, SecretName::IntervalsApiKey)
                    .await?
                    .is_some(),
                strava_secret: read_secret(&secrets, SecretName::StravaClientSecret)
                    .await?
                    .is_some(),
                strava_connected: read_secret(&secrets, SecretName::StravaConnection)
                    .await?
                    .is_some(),
            })
        })
    }

    /// Save the intervals.icu API key and, with intervals.icu on, check it. A key
    /// intervals.icu refuses isn't kept.
    pub fn save_intervals_key(&self, key: Secret) -> Job<KeyCheck> {
        let shared = Arc::clone(&self.shared);
        self.spawn(async move {
            write_secret(&shared.secrets, SecretName::IntervalsApiKey, Some(key)).await?;
            let check = if shared.lock().enabled.intervals {
                match shared.intervals().check_key().await {
                    Ok(()) => KeyCheck::Accepted,
                    Err(SyncError::KeyRefused(_)) => {
                        write_secret(&shared.secrets, SecretName::IntervalsApiKey, None).await?;
                        return Ok(KeyCheck::Refused);
                    }
                    Err(e) => KeyCheck::NotChecked(e.to_string()),
                }
            } else {
                KeyCheck::NotChecked("intervals.icu is off".to_string())
            };
            shared.setup_changed(Service::Intervals);
            Ok(check)
        })
    }

    /// Forget the intervals.icu API key.
    pub fn remove_intervals_key(&self) -> Job<()> {
        self.write(SecretName::IntervalsApiKey, None)
    }

    /// Save the Strava client secret.
    pub fn save_strava_secret(&self, secret: Secret) -> Job<()> {
        let shared = Arc::clone(&self.shared);
        self.spawn(async move {
            write_secret(
                &shared.secrets,
                SecretName::StravaClientSecret,
                Some(secret),
            )
            .await?;
            shared.setup_changed(Service::Strava);
            Ok(())
        })
    }

    /// Forget the Strava client secret.
    pub fn remove_strava_secret(&self) -> Job<()> {
        self.write(SecretName::StravaClientSecret, None)
    }

    /// Start connecting Strava: returns the page to open in the browser, and the job that
    /// finishes when Strava sends the rider back (or after five minutes).
    pub fn connect_strava(&self) -> Result<(String, Job<()>), SyncError> {
        let (enabled, client_id) = {
            let state = self.shared.lock();
            (state.enabled, state.client_id)
        };
        if !enabled.strava {
            return Err(SyncError::Off(Service::Strava));
        }
        let client_id = client_id.ok_or(SyncError::NoClientId)?;
        let callback = Callback::open()?;
        let state = Uuid::new_v4().simple().to_string();
        let url = Strava::authorize_url(client_id, &callback.redirect_uri, &state);
        let shared = Arc::clone(&self.shared);
        let job = self.spawn(async move {
            let granted = callback.wait(&state, CONNECT_WAIT).await?;
            shared
                .strava(Some(client_id))
                .connect(granted.code.expose(), &granted.scope)
                .await?;
            tracing::info!("Strava connected");
            shared.setup_changed(Service::Strava);
            Ok(())
        });
        Ok((url, job))
    }

    /// Disconnect Strava: ask Strava to forget the app's access, and forget the tokens.
    /// The result is a warning if Strava couldn't be told.
    pub fn disconnect_strava(&self) -> Job<Option<String>> {
        let shared = Arc::clone(&self.shared);
        self.spawn(async move {
            let client_id = shared.lock().client_id;
            let warning = shared.strava(client_id).disconnect().await?;
            tracing::info!("Strava disconnected");
            Ok(warning)
        })
    }

    /// The rides planned on intervals.icu for `date`.
    pub fn planned_workouts(&self, date: NaiveDate) -> Job<Vec<PlannedWorkout>> {
        if !self.enabled().intervals {
            return Job::done(Err(SyncError::Off(Service::Intervals)));
        }
        let shared = Arc::clone(&self.shared);
        self.spawn(async move {
            let planned = shared.intervals().planned_workouts(date).await?;
            Ok(planned
                .into_iter()
                .filter(PlannedWorkout::is_ride)
                .collect())
        })
    }

    /// A planned workout's `.mrc` file.
    pub fn download_workout(&self, event_id: i64) -> Job<Vec<u8>> {
        if !self.enabled().intervals {
            return Job::done(Err(SyncError::Off(Service::Intervals)));
        }
        let shared = Arc::clone(&self.shared);
        self.spawn(async move { shared.intervals().download_workout(event_id).await })
    }

    /// intervals.icu's estimate of the rider's FTP (eFTP), in watts, if it has one.
    pub fn eftp(&self, today: NaiveDate) -> Job<Option<f64>> {
        if !self.enabled().intervals {
            return Job::done(Err(SyncError::Off(Service::Intervals)));
        }
        let shared = Arc::clone(&self.shared);
        self.spawn(async move { shared.intervals().eftp(today).await })
    }

    /// The workouts on the rider's intervals.icu calendar from `first` to `last`.
    pub fn calendar_workouts(
        &self,
        first: NaiveDate,
        last: NaiveDate,
    ) -> Job<Vec<CalendarWorkout>> {
        if !self.enabled().intervals {
            return Job::done(Err(SyncError::Off(Service::Intervals)));
        }
        let shared = Arc::clone(&self.shared);
        self.spawn(async move { shared.intervals().calendar_workouts(first, last).await })
    }

    /// Put a planned week on the rider's intervals.icu calendar; how many were added.
    pub fn add_workouts(
        &self,
        first: NaiveDate,
        last: NaiveDate,
        events: Vec<NewWorkoutEvent>,
    ) -> Job<usize> {
        if !self.enabled().intervals {
            return Job::done(Err(SyncError::Off(Service::Intervals)));
        }
        let shared = Arc::clone(&self.shared);
        self.spawn(async move {
            let added = shared
                .intervals()
                .add_workouts(first, last, &events)
                .await?;
            tracing::info!("{added} planned rides added to intervals.icu");
            Ok(added)
        })
    }

    fn write(&self, name: SecretName, secret: Option<Secret>) -> Job<()> {
        let secrets = Arc::clone(&self.shared.secrets);
        self.spawn(async move { write_secret(&secrets, name, secret).await })
    }

    fn spawn<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = Result<T, SyncError>> + Send + 'static,
    ) -> Job<T> {
        let (sender, job) = Job::channel();
        self.runtime.spawn(async move {
            let _ = sender.send(work.await);
        });
        job
    }
}

/// One queued ride's uploads as the screens show them.
fn status_of(state: &State, entry: &RideUploads, now: DateTime<Utc>) -> RideStatus {
    let shown = |service: Service| {
        let upload = entry.upload(service)?;
        let working = state
            .working
            .as_ref()
            .is_some_and(|(path, s)| *path == entry.ride && *s == service);
        Some(match queue::shown(upload, state.enabled.on(service), now) {
            Shown::Retrying { .. } | Shown::NeedsSetup(_) | Shown::Failed(_) if working => {
                Shown::Uploading
            }
            shown => shown,
        })
    };
    RideStatus {
        intervals: shown(Service::Intervals),
        strava: shown(Service::Strava),
    }
}

fn enabled(settings: &Settings) -> Enabled {
    Enabled {
        intervals: settings.intervals.enabled,
        strava: settings.strava.enabled,
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now(&self) -> DateTime<Utc> {
        (self.clock)()
    }

    fn intervals(&self) -> Intervals {
        Intervals::new(Arc::clone(&self.transport), Arc::clone(&self.secrets))
    }

    fn strava(&self, client_id: Option<u64>) -> Strava {
        Strava::new(
            Arc::clone(&self.transport),
            Arc::clone(&self.secrets),
            client_id,
        )
    }

    /// The rider fixed something on `service`: try its waiting uploads now.
    fn setup_changed(&self, service: Service) {
        let now = self.now();
        queue::setup_changed(&mut self.lock().rides, service, now);
        self.changed();
    }

    /// The queue changed: save it and wake the worker.
    fn changed(&self) {
        self.save();
        self.wake.notify_one();
    }

    fn save(&self) {
        let _saving = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let rides = self.lock().rides.clone();
        let result = save_uploads(&self.file, &rides);
        let mut state = self.lock();
        match result {
            Ok(()) => {
                if state
                    .problem
                    .as_deref()
                    .is_some_and(|p| p.starts_with("couldn't save"))
                {
                    state.problem = None;
                }
            }
            Err(e) => {
                tracing::error!("Couldn't save the upload list: {e}");
                state.problem = Some(format!(
                    "couldn't save the upload list in {}: {e}",
                    self.file.display()
                ));
            }
        }
    }

    /// The next upload to do, marked as being done; or how long to sleep.
    fn next_step(&self) -> Result<Step, Option<StdDuration>> {
        let now = self.now();
        let mut state = self.lock();
        match queue::next_due(&state.rides, state.enabled, now) {
            Some((index, service)) => {
                let ride = state.rides[index].clone();
                let upload = ride
                    .upload(service)
                    .cloned()
                    .expect("next_due only finds uploads that exist");
                state.working = Some((ride.ride.clone(), service));
                Ok(Step {
                    ride,
                    service,
                    upload,
                    client_id: state.client_id,
                })
            }
            None => {
                state.working = None;
                Err(queue::next_wake(&state.rides, state.enabled)
                    .map(|at| (at - now).to_std().unwrap_or_default()))
            }
        }
    }

    /// Record how a step went. If the rider asked to try again while it ran, their ask
    /// stands, unless the step finished the upload. The step counts as being done until
    /// the queue is saved, so the app doesn't close before that.
    fn record(&self, step: &Step, result: Upload) {
        {
            let mut state = self.lock();
            if let Some(slot) = state
                .rides
                .iter_mut()
                .find(|r| r.ride == step.ride.ride)
                .and_then(|r| r.upload_mut(step.service))
            {
                if *slot == step.upload || result.is_done() {
                    *slot = result;
                }
            }
        }
        self.save();
        self.lock().working = None;
    }

    /// Do one step of an upload and return where it is now.
    async fn step(&self, step: &Step) -> Upload {
        let mut upload = step.upload.clone();
        match step.service {
            Service::Intervals => match self.to_intervals(&step.ride).await {
                Ok((activity, already_there)) => {
                    tracing::info!(
                        "intervals.icu has {} as {activity}{}",
                        step.ride.ride.display(),
                        if already_there {
                            " (already there)"
                        } else {
                            ""
                        }
                    );
                    queue::done(&mut upload, activity, already_there, self.now());
                }
                Err(e) => {
                    tracing::warn!("intervals.icu upload of {}: {e}", step.ride.ride.display());
                    queue::failed(&mut upload, &e, self.now());
                }
            },
            Service::Strava => match self.to_strava(step).await {
                Ok(answer) => {
                    match &answer {
                        StravaUpload::Ready(a) | StravaUpload::Duplicate(a) => {
                            tracing::info!("Strava has {} as {a}", step.ride.ride.display())
                        }
                        StravaUpload::Failed(why) => tracing::warn!(
                            "Strava couldn't use {}: {why}",
                            step.ride.ride.display()
                        ),
                        StravaUpload::Processing(_) => {}
                    }
                    queue::strava_answered(&mut upload, answer, self.now());
                }
                Err(e) => {
                    tracing::warn!("Strava upload of {}: {e}", step.ride.ride.display());
                    queue::failed(&mut upload, &e, self.now());
                }
            },
        }
        upload
    }

    /// The ride on intervals.icu: (activity id, whether it was there already). It's
    /// looked for by `external_id` first, so a ride is never uploaded twice.
    async fn to_intervals(&self, ride: &RideUploads) -> Result<(String, bool), SyncError> {
        let intervals = self.intervals();
        let external_id = ride.external_id();
        if let Some(activity) = intervals.find_ride(&external_id, ride.local_date).await? {
            return Ok((activity, true));
        }
        let upload = ride_upload(ride).await?;
        Ok(match intervals.upload(&upload).await? {
            Uploaded::New(activity) => (activity, false),
            Uploaded::AlreadyThere(activity) => (activity.unwrap_or_default(), true),
        })
    }

    async fn to_strava(&self, step: &Step) -> Result<StravaUpload, SyncError> {
        let strava = self.strava(step.client_id);
        let now = self.now().timestamp();
        match step.upload.state {
            UploadState::Processing { id, .. } => strava.check_upload(id, now).await,
            _ => strava.upload(&ride_upload(&step.ride).await?, now).await,
        }
    }
}

/// The upload for a queued ride, with its file read in.
async fn ride_upload(ride: &RideUploads) -> Result<RideUpload, SyncError> {
    let path = ride.ride.clone();
    let fit = tokio::task::spawn_blocking(move || read_ride_for_upload(&path))
        .await
        .map_err(|_| SyncError::Stopped)?
        .map_err(SyncError::RideFile)?;
    Ok(RideUpload {
        name: ride.title.clone(),
        external_id: ride.external_id(),
        file_name: ride
            .ride
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "ride.fit".to_string()),
        fit,
        paired_event_id: ride.paired_event_id,
        local_date: ride.local_date,
    })
}

/// The worker: do each upload as it falls due, one at a time.
async fn run(shared: Arc<Shared>) {
    loop {
        match shared.next_step() {
            Ok(step) => {
                let result = shared.step(&step).await;
                shared.record(&step, result);
            }
            Err(wait) => {
                let wait = wait.map_or(LONGEST_SLEEP, |w| w.min(LONGEST_SLEEP));
                tokio::select! {
                    () = shared.wake.notified() => {}
                    () = tokio::time::sleep(wait) => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemorySecrets;
    use crate::sync::http::fake::{json, status, FakeTransport};
    use crate::sync::http::{Body, Method, Response, Unreached};
    use crate::sync::strava::Tokens;
    use chrono::TimeZone;

    struct Test {
        runtime: tokio::runtime::Runtime,
        dir: tempfile::TempDir,
        transport: Arc<FakeTransport>,
        secrets: Arc<MemorySecrets>,
        time: Arc<Mutex<DateTime<Utc>>>,
        ride: PathBuf,
    }

    fn start() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 15, 23, 47, 41).unwrap()
    }

    impl Test {
        fn new(answers: Vec<Result<Response, Unreached>>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let ride = dir.path().join("2026-12-15 1847 Sweet spot.fit");
            std::fs::write(&ride, [7u8; 32]).unwrap();
            let secrets = Arc::new(MemorySecrets::with(SecretName::IntervalsApiKey, "key"));
            Self {
                runtime: tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .unwrap(),
                dir,
                transport: Arc::new(FakeTransport::answering(answers)),
                secrets,
                time: Arc::new(Mutex::new(start())),
                ride,
            }
        }

        fn connect_strava(&self) {
            self.secrets
                .set(SecretName::StravaClientSecret, &Secret::new("secret"))
                .unwrap();
            let tokens = Tokens {
                access: Secret::new("access"),
                refresh: Secret::new("refresh"),
                expires_at: start().timestamp() + 6 * 3600,
                scope: "activity:write".to_string(),
            };
            self.secrets
                .set(SecretName::StravaConnection, &tokens.to_secret())
                .unwrap();
        }

        fn service(&self, intervals: bool, strava: bool) -> SyncService {
            let mut settings = Settings::default();
            settings.intervals.enabled = intervals;
            settings.strava.enabled = strava;
            settings.strava.client_id = Some(12345);
            let time = Arc::clone(&self.time);
            SyncService::with_parts(
                uploads_path(&self.dir.path().join("app")),
                &settings,
                self.transport.clone(),
                self.secrets.clone(),
                Arc::new(move || *time.lock().unwrap()),
                self.runtime.handle().clone(),
            )
        }

        fn advance(&self, seconds: i64) {
            *self.time.lock().unwrap() += Duration::seconds(seconds);
        }

        fn queue(&self, service: &SyncService) {
            service.upload_ride(
                &self.ride,
                "Sweet spot",
                start() - Duration::minutes(60),
                NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
                Some(4242),
            );
        }

        fn urls(&self) -> Vec<String> {
            self.transport
                .requests()
                .iter()
                .map(|r| {
                    let method = if r.method == Method::Get {
                        "GET"
                    } else {
                        "POST"
                    };
                    format!("{method} {}", r.url)
                })
                .collect()
        }
    }

    const ACTIVITIES: &str = "GET https://intervals.icu/api/v1/athlete/0/activities";

    #[test]
    fn a_saved_ride_is_looked_for_then_uploaded_once_to_intervals_icu() {
        let test = Test::new(vec![
            json("[]"),
            status(
                201,
                r#"{"icu_athlete_id":"i1","id":"i55","activities":[{"icu_athlete_id":"i1","id":"i55"}]}"#,
            ),
        ]);
        let service = test.service(true, false);
        test.queue(&service);
        assert!(service.wait_idle(StdDuration::from_secs(5)));

        assert_eq!(
            test.urls(),
            vec![ACTIVITIES.to_string(), ACTIVITIES.replace("GET", "POST")]
        );
        let sent = test.transport.requests();
        assert_eq!(
            sent[0].query_value("fields"),
            Some("id,external_id"),
            "the first request only looks"
        );
        let upload = &sent[1];
        assert_eq!(upload.method, Method::Post);
        assert_eq!(upload.query_value("name"), Some("Sweet spot"));
        assert_eq!(
            upload.query_value("external_id"),
            Some("indoor-ride-20261215T224741Z")
        );
        assert_eq!(upload.query_value("paired_event_id"), Some("4242"));
        match &upload.body {
            Body::Multipart { file, .. } => {
                assert_eq!(file.bytes, vec![7u8; 32]);
                assert_eq!(file.file_name, "2026-12-15 1847 Sweet spot.fit");
            }
            other => panic!("{other:?}"),
        }
        let shown = service.status(&test.ride).unwrap();
        assert_eq!(
            shown.intervals,
            Some(Shown::Done {
                already_there: false
            })
        );
        assert_eq!(shown.strava, None);
        assert_eq!(service.statuses().get(&test.ride), Some(&shown));

        // A restart reads the same queue and sends nothing more.
        let again = test.service(true, false);
        assert!(again.wait_idle(StdDuration::from_secs(1)));
        assert_eq!(test.transport.requests().len(), 2);
        assert_eq!(again.status(&test.ride), Some(shown));
    }

    #[test]
    fn a_ride_intervals_icu_already_has_is_not_sent_again() {
        let test = Test::new(vec![json(
            r#"[{"id":"i9","external_id":"other"},{"id":"i10","external_id":"indoor-ride-20261215T224741Z"}]"#,
        )]);
        let service = test.service(true, false);
        test.queue(&service);
        assert!(service.wait_idle(StdDuration::from_secs(5)));
        assert_eq!(test.urls(), vec![ACTIVITIES.to_string()]);
        assert_eq!(
            service.status(&test.ride).unwrap().intervals,
            Some(Shown::Done {
                already_there: true
            })
        );
    }

    #[test]
    fn no_connection_waits_and_tries_again_later_without_a_second_copy() {
        let test = Test::new(vec![Err(Unreached::Failed("no route".to_string()))]);
        let service = test.service(true, false);
        test.queue(&service);
        assert!(service.wait_idle(StdDuration::from_secs(5)));
        match service.status(&test.ride).unwrap().intervals.unwrap() {
            Shown::Retrying { at, why } => {
                assert_eq!(at, start() + Duration::seconds(30));
                assert!(why.contains("no route"), "{why}");
            }
            other => panic!("{other:?}"),
        }

        // Thirty seconds on, the upload had in fact gone through before the error: the
        // check finds it, and nothing is uploaded again.
        test.transport.then(vec![json(
            r#"[{"id":"i10","external_id":"indoor-ride-20261215T224741Z"}]"#,
        )]);
        test.advance(30);
        service.set_settings(&{
            let mut settings = Settings::default();
            settings.intervals.enabled = true;
            settings
        });
        assert!(service.wait_idle(StdDuration::from_secs(5)));
        assert_eq!(
            test.urls(),
            vec![ACTIVITIES.to_string(), ACTIVITIES.to_string()]
        );
        assert!(matches!(
            service.status(&test.ride).unwrap().intervals,
            Some(Shown::Done { .. })
        ));
    }

    #[test]
    fn a_missing_key_waits_for_the_rider_then_goes_when_it_is_saved() {
        let test = Test::new(vec![]);
        test.secrets.remove(SecretName::IntervalsApiKey).unwrap();
        let service = test.service(true, false);
        test.queue(&service);
        assert!(service.wait_idle(StdDuration::from_secs(5)));
        assert!(test.transport.requests().is_empty());
        match service.status(&test.ride).unwrap().intervals.unwrap() {
            Shown::NeedsSetup(why) => assert!(why.contains("no intervals.icu API key"), "{why}"),
            other => panic!("{other:?}"),
        }

        // Saving the key checks it, and the waiting upload goes.
        test.transport.then(vec![
            json(r#"{"athlete":{"id":"i1"}}"#),
            json("[]"),
            status(201, r#"{"id":"i56","activities":[{"id":"i56"}]}"#),
        ]);
        let mut job = service.save_intervals_key(Secret::new("new-key"));
        let check = wait_for(&mut job);
        assert_eq!(check, Ok(KeyCheck::Accepted));
        assert!(service.wait_idle(StdDuration::from_secs(5)));
        assert!(matches!(
            service.status(&test.ride).unwrap().intervals,
            Some(Shown::Done { .. })
        ));
    }

    #[test]
    fn a_refused_key_is_not_kept() {
        let test = Test::new(vec![status(
            401,
            r#"{"status":401,"error":"Unauthorized"}"#,
        )]);
        let service = test.service(true, false);
        let mut job = service.save_intervals_key(Secret::new("wrong"));
        assert_eq!(wait_for(&mut job), Ok(KeyCheck::Refused));
        assert_eq!(test.secrets.get(SecretName::IntervalsApiKey).unwrap(), None);
    }

    #[test]
    fn nothing_is_sent_to_a_service_that_is_off() {
        let test = Test::new(vec![]);
        let service = test.service(false, false);
        test.queue(&service);
        assert_eq!(service.status(&test.ride), None, "nothing queued");

        let mut job = service.planned_workouts(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap());
        assert_eq!(wait_for(&mut job), Err(SyncError::Off(Service::Intervals)));
        let mut job = service.save_intervals_key(Secret::new("key-2"));
        assert!(matches!(wait_for(&mut job), Ok(KeyCheck::NotChecked(_))));
        assert!(matches!(
            service.connect_strava(),
            Err(SyncError::Off(Service::Strava))
        ));
        assert!(test.transport.requests().is_empty());

        // A ride queued while they were on waits while they're off.
        let both = Enabled {
            intervals: true,
            strava: true,
        };
        let queued = RideUploads::new(
            test.ride.clone(),
            "Sweet spot",
            start(),
            NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
            None,
            both,
            start(),
        );
        save_uploads(&uploads_path(&test.dir.path().join("app")), &[queued]).unwrap();
        let off = test.service(false, false);
        assert!(off.wait_idle(StdDuration::from_secs(1)));
        assert!(test.transport.requests().is_empty());
        let shown = off.status(&test.ride).unwrap();
        assert_eq!(shown.intervals, Some(Shown::Off));
        assert_eq!(shown.strava, Some(Shown::Off));
    }

    #[test]
    fn strava_gets_the_file_then_is_checked_until_the_activity_is_ready() {
        let test = Test::new(vec![
            status(
                201,
                r#"{"id":7,"external_id":"x","error":null,"status":"Your activity is still being processed.","activity_id":null}"#,
            ),
            json(r#"{"id":7,"error":null,"status":"Your activity is ready.","activity_id":99}"#),
        ]);
        test.connect_strava();
        let service = test.service(false, true);
        test.queue(&service);
        assert!(service.wait_idle(StdDuration::from_secs(5)));
        assert_eq!(
            service.status(&test.ride).unwrap().strava,
            Some(Shown::Processing)
        );
        assert!(service.active(), "a check is due in two seconds");

        test.advance(2);
        service.set_settings(&{
            let mut settings = Settings::default();
            settings.strava.enabled = true;
            settings.strava.client_id = Some(12345);
            settings
        });
        assert!(service.wait_idle(StdDuration::from_secs(5)));
        assert_eq!(
            test.urls(),
            vec![
                "POST https://www.strava.com/api/v3/uploads".to_string(),
                "GET https://www.strava.com/api/v3/uploads/7".to_string(),
            ]
        );
        assert_eq!(
            service.status(&test.ride).unwrap().strava,
            Some(Shown::Done {
                already_there: false
            })
        );
        assert!(!service.active());
    }

    #[test]
    fn uploading_again_from_history_only_redoes_what_is_not_done() {
        let test = Test::new(vec![
            json(r#"[{"id":"i10","external_id":"indoor-ride-20261215T224741Z"}]"#),
            status(
                400,
                r#"{"message":"Bad Request","errors":[{"resource":"Upload","field":"data","code":"empty"}]}"#,
            ),
        ]);
        test.connect_strava();
        let service = test.service(true, true);
        test.queue(&service);
        assert!(service.wait_idle(StdDuration::from_secs(5)));
        let shown = service.status(&test.ride).unwrap();
        assert!(matches!(shown.intervals, Some(Shown::Done { .. })));
        assert!(matches!(shown.strava, Some(Shown::Failed(_))), "{shown:?}");

        test.transport.then(vec![status(
            201,
            r#"{"id":8,"error":"2026-12-15 1847 Sweet spot.fit duplicate of activity 98","status":"There was an error processing your activity.","activity_id":null}"#,
        )]);
        test.queue(&service);
        assert!(service.wait_idle(StdDuration::from_secs(5)));
        assert_eq!(
            test.transport.requests().len(),
            3,
            "intervals.icu not asked again"
        );
        assert_eq!(
            service.status(&test.ride).unwrap().strava,
            Some(Shown::Done {
                already_there: true
            })
        );
    }

    fn wait_for<T>(job: &mut Job<T>) -> Result<T, SyncError> {
        let until = Instant::now() + StdDuration::from_secs(5);
        loop {
            if let Some(result) = job.take() {
                return result;
            }
            assert!(Instant::now() < until, "the job didn't finish");
            std::thread::sleep(StdDuration::from_millis(10));
        }
    }
}
