//! Application shell: owns the long-lived services and routes between screens.
//!
//! Screens render state and return what the rider asked for; this file turns those
//! requests into calls on the sensor manager, the data folder and the ride driver.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, NaiveDate, SubsecRound, Utc};

use crossbeam::channel::Receiver;
use eframe::egui;
use tokio::sync::Mutex as TokioMutex;

use rustride::ai::debrief::{ride_report, RideToDebrief};
use rustride::ai::Ai;
use rustride::metrics::ftp::ftp_suggestion;
use rustride::metrics::planner::{monday_of, week_dates, Candidate};
use rustride::platform::{Beeper, KeepAwake};
use rustride::ride::driver::{self, RideHandle};
use rustride::ride::plan::{power_limits, ride_settings, step_limits, RideChoice};
use rustride::ride::{FinishedRide, RideController, RideRequest};
use rustride::sensors::trainer::TrainerTask;
use rustride::sensors::types::{ConnectionState, SensorEvent};
use rustride::sensors::SensorManager;
use rustride::storage::config::get_data_dir;
use rustride::storage::data_folder::DataFolder;
use rustride::storage::ftp_history::source as ftp_source;
use rustride::storage::local::{first_settings, suggested_data_folder, LocalConfig, LOCAL_FILE};
use rustride::storage::plan_links::{plan_links_path, PlanLinks};
use rustride::storage::ride_files::save_ride_file;
use rustride::storage::ride_history::{load_ride, load_ride_history};
use rustride::storage::settings::Settings;
use rustride::storage::workout_edit::{read_workout_text, save_workout_text, SaveError};
use rustride::storage::workout_files::{
    export_file_name, export_workout, import_download, load_library, ImportJob, ImportTask,
};
use rustride::sync::intervals::CalendarWorkout;
use rustride::sync::intervals::PlannedWorkout;
use rustride::sync::service::SyncService;
use rustride::sync::Job;
use rustride::trainer::{NoTrainer, Trainer};
use rustride::ui::screens::planner::Calendar;
use rustride::ui::screens::workout_library::{Planned, PlannedState};
use rustride::ui::screens::{
    BuilderAction, BuilderScreen, DataFolderAction, DataFolderScreen, Debrief, FtpBanner,
    HomeAction, HomeScreen, KeyJob, KeyPanel, LiveChart, PlanEntry, PlanReview, PlannerAction,
    PlannerScreen, RideAction, RideHistoryAction, RideHistoryScreen, RideScreen, RideSetupAction,
    RideSetupScreen, RideSummaryAction, RideSummaryScreen, SaveStatus, Screen, SensorSetupAction,
    SensorSetupScreen, SettingsAction, SettingsScreen, WorkoutLibraryScreen,
};
use rustride::ui::screens::{
    ImportStatus, LibraryAction, UploadsAction, UploadsJob, UploadsScreen,
};
use rustride::ui::shortcuts::{self, Shortcut};
use rustride::ui::upload_status::{short, upload_button, upload_lines};
use rustride::ui::widgets::middle_label;
use rustride::workouts::course::write_mrc;
use rustride::workouts::Workout;

/// How long `on_exit` waits for sensors to disconnect.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

/// How long `on_exit` waits for the ride to end.
const RIDE_END_TIMEOUT: Duration = Duration::from_secs(3);

/// How long `on_exit` waits for an upload in progress; anything left goes on the next
/// start.
const UPLOAD_EXIT_WAIT: Duration = Duration::from_secs(10);

/// How long today's planned rides are kept before the Workouts screen looks again.
const PLANNED_FRESH: Duration = Duration::from_secs(10 * 60);

/// How often Home asks intervals.icu for its FTP estimate.
const EFTP_FRESH: Duration = Duration::from_secs(30 * 60);

/// Where downloaded planned workouts go, under `workouts/`.
const PLANNED_FOLDER: &str = "intervals.icu";

/// A ride in progress, or just ended until the rider leaves its screen.
struct ActiveRide {
    title: String,
    /// The workout ridden, for the debrief; None for a fixed-power or free ride.
    plan: Option<Workout>,
    handle: RideHandle,
    screen: RideScreen,
    save: SaveStatus,
    /// Keeps the computer and display awake until the ride ends.
    awake: Option<KeepAwake>,
    /// The intervals.icu planned workout ridden, if it came from there.
    paired_event_id: Option<i64>,
}

/// Main application state.
pub struct RustRideApp {
    current_screen: Screen,
    /// `settings.toml` as last read or saved.
    settings: Settings,
    /// None until the rider has chosen one.
    data_folder: Option<DataFolder>,
    tokio_runtime: Arc<tokio::runtime::Runtime>,
    sensor_manager: Arc<TokioMutex<SensorManager>>,
    sensor_event_rx: Option<Receiver<SensorEvent>>,
    /// Short status line for the bottom bar
    sensor_status: String,
    /// Device IDs of sensors that are currently connected
    connected_devices: Vec<String>,
    /// The connected trainer's device ID
    trainer_device: Option<String>,
    data_folder_screen: DataFolderScreen,
    sensor_setup_screen: SensorSetupScreen,
    ride_setup_screen: RideSetupScreen,
    workout_library_screen: WorkoutLibraryScreen,
    ride_history_screen: RideHistoryScreen,
    ride_summary_screen: RideSummaryScreen,
    /// The workout being written or edited, while the builder is open.
    builder_screen: Option<BuilderScreen>,
    /// A workout import running on its own thread.
    import_task: Option<ImportTask>,
    settings_screen: SettingsScreen,
    ride: Option<ActiveRide>,
    /// The last ERG ride's trainer task, kept until it has released the trainer.
    trainer_task: Option<TrainerTask>,
    /// Started with the first ride.
    beeper: Option<Beeper>,
    /// The AI features, only while they're on in settings: with them off, no request to
    /// Anthropic can be made.
    ai: Option<Ai>,
    /// Uploads to intervals.icu and Strava, and today's planned workout. It sends nothing
    /// to a service that's off in settings.
    sync: Result<SyncService, String>,
    uploads_screen: UploadsScreen,
    /// Today's planned rides being fetched, and when they last were.
    planned_job: Option<Job<Vec<PlannedWorkout>>>,
    planned_at: Option<(NaiveDate, Instant)>,
    /// A planned workout being downloaded.
    download_job: Option<(PlannedWorkout, Job<Vec<u8>>)>,
    /// Library files downloaded from intervals.icu, with their planned workout's id, so a
    /// ride of one is linked to the plan, also after a restart.
    plan_links: PlanLinks,
    /// Show the planned workout being downloaded in Workouts once it's in (it was asked
    /// for from Home).
    open_when_downloaded: bool,
    /// intervals.icu's FTP estimate being fetched, when it last was, and what Home shows.
    eftp_job: Option<Job<Option<f64>>>,
    eftp_at: Option<Instant>,
    last_eftp: Option<f64>,
    ftp_banner: Option<FtpBanner>,
    /// The weekly planner, its calendar being read and its week being sent.
    planner_screen: Option<PlannerScreen>,
    calendar_job: Option<Job<Vec<CalendarWorkout>>>,
    send_job: Option<Job<usize>>,
}

impl RustRideApp {
    /// Create the app: open the data folder (or ask for one) and start Bluetooth.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let local = LocalConfig::load(&local_config_path());
        let mut data_folder_screen = DataFolderScreen::new(
            local
                .data_folder
                .clone()
                .unwrap_or_else(suggested_data_folder),
        );
        let (data_folder, settings) = match &local.data_folder {
            Some(root) => match open_data_folder(root) {
                Ok((folder, settings)) => (Some(folder), settings),
                Err(e) => {
                    data_folder_screen.error = Some(e);
                    (None, Settings::default())
                }
            },
            None => (None, Settings::default()),
        };

        if let Some(folder) = &data_folder {
            // The first FTP in the history, or one changed in settings.toml by hand.
            if let Err(e) = folder.record_ftp(
                Local::now().date_naive(),
                settings.rider.ftp_watts,
                ftp_source::SETTINGS,
            ) {
                tracing::error!("FTP history: {e}");
            }
        }

        rustride::ui::theme::install(&cc.egui_ctx);
        rustride::ui::theme::apply(&cc.egui_ctx, settings.display.theme);

        let tokio_runtime =
            Arc::new(tokio::runtime::Runtime::new().expect("Failed to create the tokio runtime"));

        let mut sensor_manager = SensorManager::with_defaults();
        sensor_manager.set_controller_buttons(settings.controller.used_ids());
        let sensor_event_rx = Some(sensor_manager.event_receiver());
        let sensor_status = match tokio_runtime.block_on(sensor_manager.initialize()) {
            Ok(()) => {
                tracing::info!("Bluetooth adapter initialized");
                "No sensors connected".to_string()
            }
            Err(e) => {
                tracing::error!("Failed to initialize Bluetooth: {e}");
                "Bluetooth unavailable: check that it is on and the app may use it".to_string()
            }
        };

        Self {
            current_screen: if data_folder.is_some() {
                Screen::Home
            } else {
                Screen::DataFolder
            },
            settings_screen: SettingsScreen::new(
                settings.profile(),
                settings.keys.clone(),
                settings.ai.enabled,
            ),
            ai: start_ai(&settings, &tokio_runtime),
            sync: start_sync(&settings, &tokio_runtime),
            uploads_screen: UploadsScreen::new(&settings, None),
            planned_job: None,
            planned_at: None,
            download_job: None,
            plan_links: PlanLinks::load(&plan_links_path(&get_data_dir())),
            open_when_downloaded: false,
            eftp_job: None,
            eftp_at: None,
            last_eftp: None,
            ftp_banner: None,
            planner_screen: None,
            calendar_job: None,
            send_job: None,
            settings,
            data_folder,
            tokio_runtime,
            sensor_manager: Arc::new(TokioMutex::new(sensor_manager)),
            sensor_event_rx,
            sensor_status,
            connected_devices: Vec::new(),
            trainer_device: None,
            data_folder_screen,
            sensor_setup_screen: SensorSetupScreen::new(),
            ride_setup_screen: RideSetupScreen::new(),
            workout_library_screen: WorkoutLibraryScreen::new(),
            ride_history_screen: RideHistoryScreen::default(),
            ride_summary_screen: RideSummaryScreen::default(),
            builder_screen: None,
            import_task: None,
            ride: None,
            trainer_task: None,
            beeper: None,
        }
    }

    /// Run an async job on the sensor manager without blocking the UI.
    fn with_sensor_manager<F, Fut>(&self, label: &'static str, job: F)
    where
        F: FnOnce(Arc<TokioMutex<SensorManager>>) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<(), rustride::sensors::SensorError>> + Send,
    {
        let manager = self.sensor_manager.clone();
        self.tokio_runtime.spawn(async move {
            if let Err(e) = job(manager.clone()).await {
                tracing::error!("{label} failed: {e}");
                // Show it in the status bar too, not only in the log.
                manager
                    .lock()
                    .await
                    .report_error(format!("{label} failed: {e}"));
            }
        });
    }

    fn handle_sensor_setup_action(&mut self, action: SensorSetupAction) {
        match action {
            SensorSetupAction::None => {}
            SensorSetupAction::StartScan => {
                self.sensor_setup_screen.begin_scan();
                self.with_sensor_manager("Starting the scan", |m| async move {
                    m.lock().await.start_discovery().await
                });
            }
            SensorSetupAction::StopScan => {
                self.sensor_setup_screen.set_scanning(false);
                self.with_sensor_manager("Stopping the scan", |m| async move {
                    m.lock().await.stop_discovery().await
                });
            }
            SensorSetupAction::Connect(device_id) => {
                self.sensor_setup_screen
                    .update_connection_state(&device_id, ConnectionState::Connecting);
                self.with_sensor_manager("Connecting", |m| async move {
                    m.lock().await.connect(&device_id).await
                });
            }
            SensorSetupAction::Disconnect(device_id) => {
                self.with_sensor_manager("Disconnecting", |m| async move {
                    m.lock().await.disconnect(&device_id).await
                });
            }
            SensorSetupAction::Navigate(screen) => self.navigate(screen),
        }
    }

    /// Drain sensor events and apply them to the screens. Readings don't come this way:
    /// the ride driver takes them straight from the sensor manager.
    fn process_sensor_events(&mut self) {
        let Some(rx) = &self.sensor_event_rx else {
            return;
        };
        let events: Vec<SensorEvent> = rx.try_iter().collect();

        for event in events {
            match event {
                SensorEvent::Discovered(sensor) => {
                    tracing::debug!("Discovered {} ({})", sensor.name, sensor.device_id);
                    self.sensor_setup_screen.add_discovered_sensor(sensor);
                }
                SensorEvent::ConnectionChanged { device_id, state } => {
                    tracing::info!("Sensor {device_id}: {state:?}");
                    match state {
                        ConnectionState::Connected => {
                            if !self.connected_devices.contains(&device_id) {
                                self.connected_devices.push(device_id.clone());
                            }
                        }
                        ConnectionState::Disconnected => {
                            self.connected_devices.retain(|d| d != &device_id);
                            if self.trainer_device.as_ref() == Some(&device_id) {
                                self.trainer_device = None;
                            }
                        }
                        ConnectionState::Connecting | ConnectionState::Reconnecting => {}
                    }
                    self.sensor_status = match state {
                        ConnectionState::Connecting => "Connecting…".to_string(),
                        ConnectionState::Reconnecting => "Reconnecting…".to_string(),
                        _ => match self.connected_devices.len() {
                            0 => "No sensors connected".to_string(),
                            1 => "1 sensor connected".to_string(),
                            n => format!("{n} sensors connected"),
                        },
                    };
                    self.sensor_setup_screen
                        .update_connection_state(&device_id, state);
                }
                SensorEvent::Data(_) => {}
                SensorEvent::Buttons(ids) => {
                    tracing::info!("Controller pressed {ids:02x?}");
                    // Only a ride uses the buttons.
                    if let Some(ride) = &mut self.ride {
                        ride.screen.press(ids);
                    }
                }
                SensorEvent::ScanStarted => self.sensor_setup_screen.set_scanning(true),
                SensorEvent::ScanStopped => self.sensor_setup_screen.set_scanning(false),
                SensorEvent::DevicesSeen(count) => self.sensor_setup_screen.set_devices_seen(count),
                SensorEvent::TrainerInfo { device_id, info } => {
                    tracing::info!("Trainer {device_id} connected");
                    self.trainer_device = Some(device_id);
                    self.sensor_setup_screen.set_trainer_report(info.report());
                }
                SensorEvent::Error(err) => {
                    tracing::error!("Sensor error: {err}");
                    self.sensor_status = format!("Sensor error: {err}");
                }
            }
        }
    }

    fn navigate(&mut self, screen: Screen) {
        tracing::debug!("Navigating from {:?} to {:?}", self.current_screen, screen);
        match screen {
            Screen::RideSetup => self.refresh_ride_setup(),
            Screen::WorkoutLibrary => self.refresh_library(),
            Screen::RideHistory => self.refresh_ride_history(),
            Screen::Settings => {
                self.open_key_panel();
                self.settings_screen.ftp_history = self.read_ftp_history();
            }
            Screen::Home => {
                self.refresh_eftp(false);
                self.refresh_planned(false);
            }
            Screen::Planner => self.open_planner(),
            Screen::Uploads => self.open_uploads(),
            _ => {}
        }
        self.current_screen = screen;
        if screen == Screen::WorkoutLibrary {
            self.refresh_planned(false);
        }
    }

    /// Read the rides in `rides/` again.
    fn refresh_ride_history(&mut self) {
        let screen = &mut self.ride_history_screen;
        let Some(folder) = &self.data_folder else {
            screen.rides.clear();
            screen.error = Some("There is no data folder.".to_string());
            return;
        };
        match load_ride_history(folder) {
            Ok(rides) => {
                screen.rides = rides;
                screen.error = None;
            }
            Err(e) => {
                tracing::error!("Ride history: {e}");
                screen.rides.clear();
                screen.error = Some(e.to_string());
            }
        }
    }

    fn handle_ride_history_action(&mut self, action: RideHistoryAction) {
        match action {
            RideHistoryAction::Home => self.navigate(Screen::Home),
            RideHistoryAction::Refresh => self.refresh_ride_history(),
            RideHistoryAction::OpenFolder => self.open_rides_folder(),
            RideHistoryAction::Open(index) => {
                if let Some(ride) = self.ride_history_screen.rides.get(index) {
                    self.ride_summary_screen.ride = Some(ride.clone());
                    self.navigate(Screen::RideSummary);
                }
            }
        }
    }

    fn open_rides_folder(&mut self) {
        if let Some(folder) = &self.data_folder {
            if let Err(e) = open::that(folder.rides_dir()) {
                tracing::error!("Could not open the rides folder: {e}");
                self.sensor_status = format!("Could not open the rides folder: {e}");
            }
        }
    }

    /// Use `root` as the data folder from now on.
    fn choose_data_folder(&mut self, root: PathBuf, ctx: &egui::Context) {
        let (folder, settings) = match open_data_folder(&root) {
            Ok(opened) => opened,
            Err(e) => {
                self.data_folder_screen.error = Some(e);
                return;
            }
        };
        let local = LocalConfig {
            data_folder: Some(root),
            ..LocalConfig::load(&local_config_path())
        };
        if let Err(e) = local.save(&local_config_path()) {
            // The folder works for this session; the rider is asked again next time.
            tracing::error!("Could not remember the data folder: {e}");
            self.sensor_status = format!("Could not remember the data folder: {e}");
        }
        self.data_folder = Some(folder);
        self.use_settings(settings, ctx);
        self.data_folder_screen.error = None;
        self.navigate(Screen::Home);
    }

    fn use_settings(&mut self, settings: Settings, ctx: &egui::Context) {
        self.settings_screen = SettingsScreen::new(
            settings.profile(),
            settings.keys.clone(),
            settings.ai.enabled,
        );
        rustride::ui::theme::apply(ctx, settings.display.theme);
        self.settings = settings;
        self.settings_changed();
        // The first FTP in a new data folder, or one changed in settings.toml by hand.
        self.note_ftp(ftp_source::SETTINGS);
    }

    /// The settings changed: start or stop what depends on them.
    fn settings_changed(&mut self) {
        self.sync_ai();
        let buttons = self.settings.controller.used_ids();
        self.with_sensor_manager("Updating the controller's buttons", |m| async move {
            m.lock().await.set_controller_buttons(buttons);
            Ok(())
        });
        if let Ok(sync) = &self.sync {
            sync.set_settings(&self.settings);
        }
        if !self.settings.intervals.enabled {
            self.workout_library_screen.planned = None;
            self.planned_job = None;
            self.planned_at = None;
        }
    }

    /// Start or stop the AI features to match the settings.
    fn sync_ai(&mut self) {
        let wanted = &self.settings.ai;
        match &self.ai {
            Some(ai) if wanted.enabled && ai.model() == wanted.model => {}
            _ => {
                if self.ai.take().is_some() {
                    tracing::info!("AI features off");
                }
                self.ai = start_ai(&self.settings, &self.tokio_runtime);
            }
        }
        if self.ai.is_none() {
            self.settings_screen.ai_key = None;
            if self.settings.ai.enabled {
                self.sensor_status = "The AI features couldn't start; the log says why".to_string();
            }
        }
    }

    /// Show the Claude API key section on the Settings screen, checking whether a key is
    /// saved.
    fn open_key_panel(&mut self) {
        self.settings_screen.ai_key = self
            .ai
            .as_ref()
            .map(|ai| KeyPanel::new(ai.model(), ai.key_saved()));
    }

    /// Open the Uploads screen, reading what the keychain holds.
    fn open_uploads(&mut self) {
        let error = self.reload_settings();
        let saved = self.sync.as_ref().ok().map(SyncService::saved);
        self.uploads_screen = UploadsScreen::new(&self.settings, saved);
        self.uploads_screen.problem = match &self.sync {
            Ok(sync) => sync.problem(),
            Err(e) => Some(format!("Uploads couldn't start: {e}")),
        };
        if let Some(error) = error {
            self.uploads_screen.save_failed(error);
        }
    }

    fn handle_uploads_action(&mut self, action: UploadsAction) {
        let screen = &mut self.uploads_screen;
        let sync = match (&action, &self.sync) {
            (UploadsAction::None, _) => return,
            (UploadsAction::Back, _) => return self.navigate(Screen::Home),
            (UploadsAction::Save, _) => return self.save_upload_settings(),
            (UploadsAction::OpenPage(page), _) => {
                if let Err(e) = open::that(page) {
                    tracing::error!("Could not open the browser: {e}");
                    screen.save_failed(format!("Could not open the browser: {e}"));
                }
                return;
            }
            (_, Ok(sync)) => sync,
            (_, Err(e)) => return screen.save_failed(format!("Uploads couldn't start: {e}")),
        };
        match action {
            UploadsAction::SaveIntervalsKey(key) => {
                screen.start(UploadsJob::SaveKey(sync.save_intervals_key(key)))
            }
            UploadsAction::RemoveIntervalsKey => {
                screen.start(UploadsJob::RemoveKey(sync.remove_intervals_key()))
            }
            UploadsAction::SaveStravaSecret(secret) => {
                screen.start(UploadsJob::SaveSecret(sync.save_strava_secret(secret)))
            }
            UploadsAction::RemoveStravaSecret => {
                screen.start(UploadsJob::RemoveSecret(sync.remove_strava_secret()))
            }
            UploadsAction::ConnectStrava => match sync.connect_strava() {
                Ok((page, job)) => {
                    tracing::info!("Connecting Strava in the browser");
                    if let Err(e) = open::that(&page) {
                        tracing::error!("Could not open the browser for Strava: {e}");
                    }
                    screen.start(UploadsJob::Connect(job));
                    screen.connect_page = Some(page);
                }
                Err(e) => screen.connect_failed(&e),
            },
            UploadsAction::DisconnectStrava => {
                screen.start(UploadsJob::Disconnect(sync.disconnect_strava()))
            }
            UploadsAction::None
            | UploadsAction::Back
            | UploadsAction::Save
            | UploadsAction::OpenPage(_) => {}
        }
    }

    /// Save the Uploads screen's switches and Client ID to `settings.toml`.
    fn save_upload_settings(&mut self) {
        let Some(folder) = &self.data_folder else {
            self.uploads_screen
                .save_failed("Choose a data folder first.".to_string());
            return;
        };
        let (intervals, strava, client_id) = match self.uploads_screen.edited() {
            Ok(edited) => edited,
            Err(why) => return self.uploads_screen.save_failed(why),
        };
        // Start from the file as it is now, keeping hand edits made since it was read.
        let mut settings = match folder.load_settings() {
            Ok(settings) => settings,
            Err(e) => return self.uploads_screen.save_failed(format!("Not saved: {e}")),
        };
        settings.intervals.enabled = intervals;
        settings.strava.enabled = strava;
        settings.strava.client_id = client_id;
        if let Err(e) = folder.save_settings(&settings) {
            tracing::error!("Upload settings not saved: {e}");
            return self.uploads_screen.save_failed(format!("Not saved: {e}"));
        }
        tracing::info!("Uploads: intervals.icu {intervals}, Strava {strava}");
        self.uploads_screen.mark_saved();
        self.settings = settings;
        self.settings_changed();
    }

    /// Look on intervals.icu for today's planned rides, unless they were looked up
    /// recently (`force`: look anyway).
    fn refresh_planned(&mut self, force: bool) {
        let sync = match &self.sync {
            Ok(sync) if self.settings.intervals.enabled => sync,
            _ => {
                self.workout_library_screen.planned = None;
                return;
            }
        };
        let today = Local::now().date_naive();
        let fresh = self
            .planned_at
            .is_some_and(|(day, at)| day == today && at.elapsed() < PLANNED_FRESH)
            && matches!(
                self.workout_library_screen.planned,
                Some(Planned {
                    state: PlannedState::Ready(_),
                    ..
                })
            );
        if (fresh && !force) || self.planned_job.is_some() {
            return;
        }
        self.planned_job = Some(sync.planned_workouts(today));
        self.planned_at = Some((today, Instant::now()));
        let planned = self
            .workout_library_screen
            .planned
            .get_or_insert_with(Planned::default);
        planned.state = PlannedState::Loading;
    }

    /// Download a planned workout into the library; `open`: show it in Workouts once it's
    /// in. Nothing starts while another download runs.
    fn get_planned(&mut self, ride: PlannedWorkout, open: bool) {
        let (Ok(sync), None) = (&self.sync, &self.download_job) else {
            return;
        };
        if let Some(planned) = self.workout_library_screen.planned.as_mut() {
            planned.getting = Some(ride.event_id);
            planned.message = None;
        }
        let job = sync.download_workout(ride.event_id);
        self.download_job = Some((ride, job));
        self.open_when_downloaded = open;
    }

    /// Take today's planned rides, and a downloaded workout, once they're in.
    fn poll_planned(&mut self) {
        if let Some(result) = self.planned_job.as_mut().and_then(Job::take) {
            self.planned_job = None;
            let planned = self
                .workout_library_screen
                .planned
                .get_or_insert_with(Planned::default);
            planned.state = match result {
                Ok(rides) => PlannedState::Ready(rides),
                Err(e) => {
                    tracing::warn!("Today on intervals.icu: {e}");
                    PlannedState::Failed(e.to_string())
                }
            };
        }
        let Some(result) = self.download_job.as_mut().and_then(|(_, job)| job.take()) else {
            return;
        };
        let Some((ride, _)) = self.download_job.take() else {
            return;
        };
        let message = match (result, &self.data_folder) {
            (Err(e), _) => Err(format!("{} wasn't downloaded: {e}.", ride.name)),
            (Ok(_), None) => Err("Choose a data folder first.".to_string()),
            (Ok(bytes), Some(folder)) => {
                let file_name = format!("{} {}.mrc", Local::now().format("%Y-%m-%d"), ride.name);
                import_download(
                    folder,
                    PLANNED_FOLDER,
                    &file_name,
                    &bytes,
                    step_limits(&self.settings),
                )
                .map_err(|e| format!("{} couldn't be imported: {e}", ride.name))
            }
        };
        self.open_when_downloaded = false;
        let message = match message {
            Ok(downloaded) => {
                tracing::info!(
                    "Planned workout {} saved as {}",
                    ride.event_id,
                    downloaded.saved_as
                );
                self.plan_links.insert(
                    &downloaded.saved_as,
                    ride.event_id,
                    Local::now().date_naive(),
                );
                if let Err(e) = self.plan_links.save(&plan_links_path(&get_data_dir())) {
                    // The link holds until the app is closed.
                    tracing::warn!("Couldn't save the link to the plan: {e}");
                }
                if self.open_when_downloaded && self.current_screen == Screen::Home {
                    self.navigate(Screen::WorkoutLibrary);
                } else {
                    self.refresh_library();
                }
                self.workout_library_screen
                    .select(downloaded.saved_as.clone());
                let notes = downloaded.notes.join(" ");
                (
                    format!(
                        "Saved as {}; it's shown below. A ride of it is linked to the plan \
                         on intervals.icu. {notes}",
                        downloaded.saved_as
                    )
                    .trim()
                    .to_string(),
                    false,
                )
            }
            Err(error) => {
                tracing::warn!("{error}");
                (error, true)
            }
        };
        if let Some(planned) = self.workout_library_screen.planned.as_mut() {
            planned.getting = None;
            planned.message = Some(message);
        }
    }

    /// Upload a saved ride to each service that's on.
    fn upload_ride(
        &self,
        path: &Path,
        title: &str,
        started_at: DateTime<Utc>,
        paired: Option<i64>,
    ) {
        if let Ok(sync) = &self.sync {
            let local_date = started_at.with_timezone(&Local).date_naive();
            sync.upload_ride(path, title, started_at, local_date, paired);
        }
    }

    /// The summary screen's upload lines and button, for the ride it shows.
    fn refresh_summary_uploads(&mut self) {
        let screen = &mut self.ride_summary_screen;
        let (Ok(sync), Some(ride)) = (&self.sync, &screen.ride) else {
            screen.uploads.clear();
            screen.upload_button = None;
            return;
        };
        let status = sync.status(&ride.path);
        screen.uploads = status
            .as_ref()
            .map(|s| upload_lines(s, Utc::now()))
            .unwrap_or_default();
        let has_start = ride.summary.as_ref().is_ok_and(|s| s.started_at.is_some());
        screen.upload_button = if has_start {
            upload_button(status.as_ref(), sync.enabled())
        } else {
            None
        };
    }

    /// Read `settings.toml` again (it may have been edited by hand). Returns why it
    /// couldn't be used, if it couldn't.
    fn reload_settings(&mut self) -> Option<String> {
        let Some(folder) = &self.data_folder else {
            return Some("Choose a data folder first.".to_string());
        };
        match folder.load_settings() {
            Ok(settings) => {
                if settings != self.settings {
                    tracing::info!("settings.toml changed; using the new settings");
                    self.settings_screen = SettingsScreen::new(
                        settings.profile(),
                        settings.keys.clone(),
                        settings.ai.enabled,
                    );
                    self.settings = settings;
                    self.settings_changed();
                    self.note_ftp(ftp_source::SETTINGS);
                }
                None
            }
            Err(e) => {
                tracing::error!("{e}");
                Some(format!(
                    "{e}. Using the settings from when the app last read it."
                ))
            }
        }
    }

    fn refresh_ride_setup(&mut self) {
        self.ride_setup_screen.error = self.reload_settings();
        let screen = &mut self.ride_setup_screen;
        screen.max_watts = self.settings.steady_max_watts();
        screen.fixed_watts = screen.fixed_watts.min(screen.max_watts);
        screen.heart_rate_bpm = self.settings.heart_rate_mode.target_bpm;
    }

    /// Read the settings and the library again.
    fn refresh_library(&mut self) {
        let error = self.reload_settings();
        let screen = &mut self.workout_library_screen;
        screen.error = error;
        screen.steady_max_watts = self.settings.steady_max_watts();
        screen.ftp_watts = self.settings.rider.ftp_watts;
        screen.zones = self.settings.zones.bounds();
        if let ImportStatus::Idle = screen.import {
            screen.ftp_for_watts = self.settings.rider.ftp_watts;
        }
        let Some(folder) = &self.data_folder else {
            screen.workouts.clear();
            screen.not_imported.clear();
            return;
        };
        screen.workouts_folder = folder.workouts_dir().display().to_string();
        match load_library(
            folder,
            step_limits(&self.settings),
            &self.settings.zones.bounds(),
        ) {
            Ok(library) => {
                screen.workouts = library.workouts;
                screen.not_imported = library.not_imported;
            }
            Err(e) => {
                screen.workouts.clear();
                screen.not_imported.clear();
                screen.error = Some(e.to_string());
            }
        }
    }

    fn handle_ride_setup_action(&mut self, action: RideSetupAction) {
        match action {
            RideSetupAction::None => {}
            RideSetupAction::Start(choice) => {
                if let Err(message) = self.begin_ride(choice) {
                    self.ride_setup_screen.error = Some(message);
                }
            }
            RideSetupAction::Navigate(screen) => self.navigate(screen),
        }
    }

    fn handle_library_action(&mut self, action: LibraryAction) {
        let screen = &mut self.workout_library_screen;
        match action {
            LibraryAction::None => {}
            LibraryAction::Ride(workout) => {
                let paired = screen
                    .selected()
                    .and_then(|relative| self.plan_links.event_for(relative));
                match self.begin_ride(RideChoice::Workout(workout)) {
                    Ok(()) => {
                        if let Some(ride) = self.ride.as_mut() {
                            ride.paired_event_id = paired;
                        }
                    }
                    Err(message) => self.workout_library_screen.error = Some(message),
                }
            }
            LibraryAction::RefreshPlanned => self.refresh_planned(true),
            LibraryAction::GetPlanned(ride) => self.get_planned(ride, false),
            LibraryAction::ExportMrc(workout) => {
                screen.error = None;
                screen.notice = None;
                match self.export_mrc(&workout) {
                    Some(Ok(notice)) => self.workout_library_screen.notice = Some(notice),
                    Some(Err(error)) => self.workout_library_screen.error = Some(error),
                    None => {}
                }
            }
            LibraryAction::NewWorkout => {
                self.builder_screen = Some(BuilderScreen::new_workout(
                    step_limits(&self.settings),
                    self.settings.zones.bounds(),
                ));
                self.navigate(Screen::Builder);
            }
            LibraryAction::Edit(relative) => self.open_in_builder(&relative),
            LibraryAction::ChooseFiles => {
                let files = rfd::FileDialog::new()
                    .set_title("Import workouts")
                    .add_filter("Workouts", &["mrc", "erg", "fit", "txt"])
                    .pick_files();
                if let Some(files) = files {
                    self.start_import(ImportJob::Chosen(files), None);
                }
            }
            LibraryAction::ChooseFolder => {
                let folder = rfd::FileDialog::new()
                    .set_title("Import a folder of workouts")
                    .pick_folder();
                if let Some(folder) = folder {
                    self.start_import(ImportJob::Chosen(vec![folder]), None);
                }
            }
            LibraryAction::Import(paths) => self.start_import(ImportJob::Chosen(paths), None),
            LibraryAction::ImportNotImported => {
                let files = screen.not_imported.iter().map(|f| f.path.clone()).collect();
                self.start_import(ImportJob::Chosen(files), None);
            }
            LibraryAction::ImportWithFtp(ftp) => {
                if let ImportStatus::Done(report) = &mut screen.import {
                    let files = std::mem::take(&mut report.needs_ftp);
                    self.start_import(ImportJob::Again(files), Some(ftp));
                }
            }
            LibraryAction::CloseReport => screen.import = ImportStatus::Idle,
            LibraryAction::Refresh => self.refresh_library(),
            LibraryAction::OpenFolder => {
                if let Some(folder) = &self.data_folder {
                    if let Err(e) = open::that(folder.workouts_dir()) {
                        screen.error = Some(format!("Could not open the workouts folder: {e}"));
                    }
                }
            }
            LibraryAction::Navigate(next) => self.navigate(next),
        }
    }

    /// Save `workout` as an `.mrc` where the rider chooses. What happened, saying what
    /// `.mrc` left out; None if the rider cancelled.
    fn export_mrc(&self, workout: &Workout) -> Option<Result<String, String>> {
        let (text, notes) = match write_mrc(workout, self.settings.rider.ftp_watts) {
            Ok(written) => written,
            Err(e) => {
                return Some(Err(format!(
                    "{} can't be exported as .mrc: {e}",
                    workout.name
                )))
            }
        };
        let path = rfd::FileDialog::new()
            .set_title("Export as .mrc")
            .set_file_name(export_file_name(&workout.name, "mrc"))
            .add_filter("TrainerRoad workout", &["mrc"])
            .save_file()?;
        Some(match export_workout(&path, &text) {
            Ok(()) => {
                tracing::info!("Exported {} to {}", workout.name, path.display());
                Ok(std::iter::once(format!("Exported to {}.", path.display()))
                    .chain(notes)
                    .collect::<Vec<_>>()
                    .join(" "))
            }
            Err(e) => Err(format!("Could not write {}: {e}", path.display())),
        })
    }

    /// Open a library file in the builder.
    fn open_in_builder(&mut self, relative: &str) {
        let Some(folder) = &self.data_folder else {
            return;
        };
        match read_workout_text(folder, relative) {
            Ok(file) => {
                self.builder_screen = Some(BuilderScreen::open(
                    file,
                    step_limits(&self.settings),
                    self.settings.zones.bounds(),
                ));
                self.navigate(Screen::Builder);
            }
            Err(e) => {
                self.workout_library_screen.error = Some(format!("Could not open {relative}: {e}"))
            }
        }
    }

    fn handle_builder_action(&mut self, action: BuilderAction, ctx: &egui::Context) {
        let Some(builder) = self.builder_screen.as_mut() else {
            return;
        };
        match action {
            BuilderAction::Close => {
                let saved = builder
                    .editing
                    .as_ref()
                    .map(|(relative, _)| relative.clone());
                self.builder_screen = None;
                self.navigate(Screen::WorkoutLibrary);
                if let Some(relative) = saved {
                    self.workout_library_screen.select(relative);
                }
            }
            BuilderAction::Quit => {
                self.builder_screen = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            BuilderAction::Save { overwrite } => {
                let Some(folder) = &self.data_folder else {
                    builder.error = Some("Choose a data folder first.".to_string());
                    return;
                };
                let saved = save_workout_text(
                    folder,
                    &builder.name,
                    &builder.text,
                    builder.editing(),
                    overwrite,
                );
                match saved {
                    Ok(saved) => builder.saved(saved),
                    Err(e @ SaveError::Changed(_)) => {
                        builder.changed_on_disk = Some(format!(
                            "{e} Save anyway to replace it with this, or don't save and \
                             compare them first."
                        ));
                    }
                    Err(e) => {
                        tracing::error!("Workout not saved: {e}");
                        builder.error = Some(format!("Not saved: {e}"));
                    }
                }
            }
            BuilderAction::AskClaude(ask) => {
                if let Some(ai) = &self.ai {
                    builder.ai_job = Some(ai.write_workout(ask));
                }
            }
            BuilderAction::ExportMrc(workout) => match self.export_mrc(&workout) {
                Some(Ok(notice)) => {
                    if let Some(builder) = self.builder_screen.as_mut() {
                        builder.error = None;
                        builder.notice = Some(notice);
                    }
                }
                Some(Err(error)) => {
                    if let Some(builder) = self.builder_screen.as_mut() {
                        builder.error = Some(error);
                    }
                }
                None => {}
            },
        }
    }

    /// Import workouts on their own thread; `poll_import` picks up the report.
    fn start_import(&mut self, job: ImportJob, ftp_for_watts: Option<u16>) {
        let screen = &mut self.workout_library_screen;
        if self.import_task.is_some() {
            return;
        }
        let Some(folder) = self.data_folder.clone() else {
            screen.error = Some("Choose a data folder first.".to_string());
            return;
        };
        tracing::info!("Importing workouts: {job:?}");
        match ImportTask::start(folder, job, ftp_for_watts, step_limits(&self.settings)) {
            Ok(task) => {
                self.import_task = Some(task);
                screen.import = ImportStatus::Running(0, 0);
            }
            Err(e) => screen.error = Some(format!("Could not start the import: {e}")),
        }
    }

    /// Show the import's progress, and its report once it's done.
    fn poll_import(&mut self, ctx: &egui::Context) {
        let Some(task) = self.import_task.as_mut() else {
            return;
        };
        if let Some(report) = task.take_report() {
            tracing::info!(
                "Import done: {} imported, {} unchanged, {} failed, {} need an FTP",
                report.imported.len(),
                report.unchanged.len(),
                report.failed.len(),
                report.needs_ftp.len()
            );
            self.import_task = None;
            self.refresh_library();
            self.workout_library_screen.import = ImportStatus::Done(report);
        } else {
            let (done, total) = task.progress();
            self.workout_library_screen.import = ImportStatus::Running(done, total);
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// Start a ride and show it, or say why it couldn't start.
    fn begin_ride(&mut self, choice: RideChoice) -> Result<(), String> {
        match self.start_ride(choice) {
            Ok(ride) => {
                tracing::info!("Ride started: {}", ride.title);
                self.ride = Some(ride);
                self.current_screen = Screen::Ride;
                Ok(())
            }
            Err(message) => {
                tracing::warn!("Ride not started: {message}");
                Err(message)
            }
        }
    }

    /// Start the ride's trainer task (in ERG) and its driver.
    fn start_ride(&mut self, choice: RideChoice) -> Result<ActiveRide, String> {
        if self.ride.is_some() {
            return Err("A ride is already open.".to_string());
        }
        let _runtime = self.tokio_runtime.enter();
        let manager = self.sensor_manager.clone();
        let manager = manager.try_lock().map_err(|_| {
            "Bluetooth is busy (connecting or scanning). Try again in a moment.".to_string()
        })?;

        let trainer: Box<dyn Trainer> = if choice.is_erg() {
            if self
                .trainer_task
                .as_ref()
                .is_some_and(|task| !task.is_finished())
            {
                return Err(
                    "Still releasing the trainer from the last ride. Try again in a few seconds."
                        .to_string(),
                );
            }
            let (trainer, task) = manager
                .start_trainer_task(
                    power_limits(&self.settings),
                    self.settings.power_limits.low_target_watts,
                )
                .ok_or_else(|| "Connect the trainer first (Sensors).".to_string())?;
            self.trainer_task = Some(task);
            Box::new(trainer)
        } else {
            Box::new(NoTrainer)
        };
        let readings = manager.readings();
        drop(manager);

        let mut controller = RideController::new(
            trainer,
            ride_settings(&self.settings),
            choice.workout(&self.settings),
        )
        .map_err(|e| e.to_string())?;
        if let Some(bpm) = choice.heart_rate_bpm() {
            controller = controller.with_heart_rate(bpm);
        }
        let sounds = self.beeper.get_or_insert_with(Beeper::start).sink();
        let handle = driver::start(controller, readings, sounds).map_err(|e| e.to_string())?;
        let plan = match &choice {
            RideChoice::Workout(workout) => Some(workout.clone()),
            RideChoice::FixedPower(_)
            | RideChoice::Gears
            | RideChoice::HeartRate(_)
            | RideChoice::Free => None,
        };
        let mut screen = RideScreen::new(
            self.settings.rider.ftp_watts,
            self.settings.zones.bounds(),
            self.settings.keys.clone(),
            self.settings.controller.clone(),
        );
        screen.live = plan
            .as_ref()
            .map(|workout| LiveChart::new(workout, self.settings.rider.ftp_watts));
        Ok(ActiveRide {
            title: choice.title(),
            plan,
            handle,
            screen,
            save: SaveStatus::NotYet,
            awake: Some(KeepAwake::start()),
            paired_event_id: None,
        })
    }

    fn show_ride(&mut self, ui: &mut egui::Ui) {
        let Some(ride) = self.ride.as_mut() else {
            self.current_screen = Screen::Home;
            return;
        };
        if ride.save == SaveStatus::NotYet {
            if let Some(finished) = ride.handle.take_finished() {
                ride.save = save_ride(self.data_folder.as_ref(), &ride.title, finished.as_ref());
                // The ride is over: the computer may sleep again.
                ride.awake = None;
                if let SaveStatus::Saved(path) = &ride.save {
                    // The summary is read back from the file, as the history shows it.
                    ride.screen.summary = load_ride(Path::new(path)).summary.ok();
                    if let (Ok(sync), Some(started)) = (
                        &self.sync,
                        ride_start(ride.screen.summary.as_ref(), finished.as_ref()),
                    ) {
                        let local_date = started.with_timezone(&Local).date_naive();
                        sync.upload_ride(
                            Path::new(path),
                            &ride.title,
                            started,
                            local_date,
                            ride.paired_event_id,
                        );
                    }
                    if let (Some(plan), Some(finished)) = (&ride.plan, &finished) {
                        ride.screen.plan_review = Some(PlanReview::new(
                            plan,
                            &finished.samples,
                            &finished.lap_ends,
                            finished.ride.ftp_at_ride,
                        ));
                    }
                    if let (Some(ai), Some(plan), Some(finished)) =
                        (&self.ai, &ride.plan, &finished)
                    {
                        let report = ride_report(&RideToDebrief {
                            workout: plan,
                            samples: &finished.samples,
                            lap_ends: &finished.lap_ends,
                            ftp_watts: finished.ride.ftp_at_ride,
                            summary: ride.screen.summary.as_ref(),
                        });
                        ride.screen.debrief =
                            Some(Debrief::Asking(ai.debrief(report.clone()), report));
                    }
                }
            }
        }
        if let (SaveStatus::Saved(path), Ok(sync)) = (&ride.save, &self.sync) {
            ride.screen.uploads = sync
                .status(Path::new(path))
                .map(|status| upload_lines(&status, Utc::now()))
                .unwrap_or_default();
        }
        let view = ride.handle.view();
        let mut done = false;
        for action in ride.screen.show(ui, &ride.title, &view, &ride.save) {
            tracing::info!(
                "Ride screen: {action:?} at {} s ({:?})",
                view.elapsed_seconds,
                view.phase
            );
            let request = match action {
                RideAction::Pause => RideRequest::Pause,
                RideAction::Resume => RideRequest::Resume,
                RideAction::SkipStep => RideRequest::SkipStep,
                RideAction::DismissMessages => RideRequest::DismissMessages,
                RideAction::ChangeIntensity(by) => RideRequest::ChangeIntensity(by),
                RideAction::ShiftUp => RideRequest::ShiftUp,
                RideAction::ShiftDown => RideRequest::ShiftDown,
                RideAction::GradeUp => RideRequest::GradeUp,
                RideAction::GradeDown => RideRequest::GradeDown,
                RideAction::SwitchMode => RideRequest::SwitchMode,
                RideAction::End => {
                    ride.handle.end();
                    continue;
                }
                RideAction::AskDebriefAgain => {
                    if let (Some(ai), Some(Debrief::Failed(_, report))) =
                        (&self.ai, &ride.screen.debrief)
                    {
                        let report = report.clone();
                        ride.screen.debrief =
                            Some(Debrief::Asking(ai.debrief(report.clone()), report));
                    }
                    continue;
                }
                RideAction::Done => {
                    // Leave only once the file is written (the save happens the frame the
                    // end arrives, which is before the screen offers Done).
                    done = ride.save != SaveStatus::NotYet;
                    continue;
                }
            };
            ride.handle.request(request);
        }
        if done {
            self.ride = None;
            self.navigate(Screen::Home);
        }
    }

    /// Save the Settings screen's profile to `settings.toml`. False if it wasn't saved.
    fn save_settings(&mut self, ctx: &egui::Context) -> bool {
        let Some(folder) = &self.data_folder else {
            self.sensor_status = "Settings not saved: no data folder".to_string();
            return false;
        };
        let profile = self.settings_screen.profile();
        // Start from the file as it is now, so hand edits made since it was read (power
        // limits aren't on the screen) are kept.
        let mut settings = match folder.load_settings() {
            Ok(settings) => settings,
            Err(e) => {
                tracing::error!("Settings not saved: {e}");
                self.sensor_status = format!("Settings not saved: {e}");
                return false;
            }
        };
        settings.apply_profile(&profile);
        settings.ai.enabled = self.settings_screen.ai_enabled();
        if let Err(e) = folder.save_settings(&settings) {
            tracing::error!("Settings not saved: {e}");
            self.sensor_status = format!("Settings not saved: {e}");
            return false;
        }
        self.settings_screen.mark_saved();
        rustride::ui::theme::apply(ctx, settings.display.theme);
        self.settings = settings;
        self.settings_changed();
        self.note_ftp(ftp_source::SETTINGS);
        true
    }

    /// Add the current FTP to `ftp-history.csv` if it's a change. A failure is shown, but
    /// the FTP is still used.
    fn note_ftp(&mut self, source: &str) {
        let Some(folder) = &self.data_folder else {
            return;
        };
        let today = Local::now().date_naive();
        match folder.record_ftp(today, self.settings.rider.ftp_watts, source) {
            Ok(true) => tracing::info!(
                "FTP {} W added to the FTP history ({source})",
                self.settings.rider.ftp_watts
            ),
            Ok(false) => {}
            Err(e) => {
                tracing::error!("FTP history: {e}");
                self.sensor_status = format!("The FTP history wasn't updated: {e}");
            }
        }
        // A suggestion made against the old FTP may no longer apply.
        self.update_ftp_banner(None);
    }

    fn read_ftp_history(&self) -> Result<Vec<rustride::storage::ftp_history::FtpChange>, String> {
        match &self.data_folder {
            Some(folder) => folder.ftp_history().map_err(|e| e.to_string()),
            None => Ok(Vec::new()),
        }
    }

    /// Ask intervals.icu for its FTP estimate, unless it was asked recently (`force`: ask
    /// anyway). Nothing is asked while intervals.icu is off.
    fn refresh_eftp(&mut self, force: bool) {
        let sync = match &self.sync {
            Ok(sync) if self.settings.intervals.enabled => sync,
            _ => {
                self.eftp_job = None;
                if matches!(self.ftp_banner, Some(FtpBanner::Suggest { .. })) {
                    self.ftp_banner = None;
                }
                return;
            }
        };
        let fresh = self.eftp_at.is_some_and(|at| at.elapsed() < EFTP_FRESH);
        if (fresh && !force) || self.eftp_job.is_some() {
            return;
        }
        self.eftp_job = Some(sync.eftp(Local::now().date_naive()));
        self.eftp_at = Some(Instant::now());
    }

    /// Take intervals.icu's FTP estimate once it's in.
    fn poll_eftp(&mut self) {
        let Some(result) = self.eftp_job.as_mut().and_then(Job::take) else {
            return;
        };
        self.eftp_job = None;
        match result {
            Ok(eftp) => {
                self.last_eftp = eftp;
                self.update_ftp_banner(None);
            }
            // Not worth interrupting the rider for: it's asked again later.
            Err(e) => tracing::warn!("intervals.icu eFTP: {e}"),
        }
    }

    /// Show, change or clear the FTP suggestion for the latest estimate. `message`
    /// replaces it with a note to the rider.
    fn update_ftp_banner(&mut self, message: Option<String>) {
        if let Some(text) = message {
            self.ftp_banner = Some(FtpBanner::Message(text));
            return;
        }
        if matches!(self.ftp_banner, Some(FtpBanner::Message(_))) {
            return;
        }
        let ftp_watts = self.settings.rider.ftp_watts;
        let declined = LocalConfig::load(&local_config_path()).declined_eftp_watts;
        self.ftp_banner = self
            .last_eftp
            .filter(|_| self.settings.intervals.enabled)
            .and_then(|eftp| {
                ftp_suggestion(
                    ftp_watts,
                    eftp,
                    self.settings.ftp.suggest_above_percent,
                    declined,
                )
            })
            .map(|eftp_watts| FtpBanner::Suggest {
                eftp_watts,
                ftp_watts,
            });
    }

    /// Open the planner on next week, with the library's plannable workouts.
    fn open_planner(&mut self) {
        let today = Local::now().date_naive();
        let planner = &self.settings.planner;
        let mut screen = PlannerScreen::new(
            today,
            monday_of(today) + chrono::Days::new(7),
            planner.weekly_tss,
            planner.day_minutes,
        );
        screen.hard_intensity = f64::from(planner.hard_intensity_percent) / 100.0;
        match &self.data_folder {
            None => {
                screen.status = Some(("Choose a data folder first.".to_string(), true));
            }
            Some(folder) => match load_library(
                folder,
                step_limits(&self.settings),
                &self.settings.zones.bounds(),
            ) {
                Ok(library) => {
                    for loaded in library.workouts {
                        let (Ok(workout), Some(stats)) = (loaded.workout, loaded.stats) else {
                            continue;
                        };
                        let plannable = !stats.has_laps
                            && stats.seconds > 0
                            && stats.target_seconds == stats.seconds;
                        match (plannable, stats.intensity_factor) {
                            (true, Some(intensity_factor)) => screen.entries.push(PlanEntry {
                                relative: loaded.relative,
                                candidate: Candidate {
                                    name: workout.name.clone(),
                                    seconds: stats.seconds,
                                    tss: stats.tss,
                                    intensity_factor,
                                },
                                workout,
                            }),
                            _ => screen.left_out += 1,
                        }
                    }
                }
                Err(e) => {
                    tracing::error!("Planner: {e}");
                    screen.status = Some((e.to_string(), true));
                }
            },
        }
        self.planner_screen = Some(screen);
        self.load_planner_calendar();
    }

    /// Read the planned week's intervals.icu calendar, then propose a week.
    fn load_planner_calendar(&mut self) {
        let Some(screen) = &mut self.planner_screen else {
            return;
        };
        self.calendar_job = None;
        match &self.sync {
            Ok(sync) if self.settings.intervals.enabled => {
                let days = week_dates(screen.monday);
                screen.calendar = Calendar::Loading;
                self.calendar_job = Some(sync.calendar_workouts(days[0], days[6]));
            }
            _ => {
                screen.calendar = Calendar::Off(
                    "intervals.icu is off: turn it on under Uploads to send a week to your \
                     calendar."
                        .to_string(),
                );
            }
        }
        screen.propose();
    }

    /// Take the planner's calendar and the result of sending a week once they're in.
    fn poll_planner(&mut self) {
        let Some(screen) = &mut self.planner_screen else {
            return;
        };
        if let Some(result) = self.calendar_job.as_mut().and_then(Job::take) {
            self.calendar_job = None;
            screen.calendar = match result {
                Ok(events) => Calendar::Ready(events),
                Err(e) => {
                    tracing::warn!("Planner calendar: {e}");
                    Calendar::Failed(e.to_string())
                }
            };
            screen.propose();
        }
        if let Some(result) = self.send_job.as_mut().and_then(Job::take) {
            self.send_job = None;
            screen.sending = false;
            screen.status = Some(match result {
                Ok(0) => (
                    "That week was already on your intervals.icu calendar; nothing was added."
                        .to_string(),
                    false,
                ),
                Ok(added) => (
                    format!("{added} rides added to your intervals.icu calendar."),
                    false,
                ),
                Err(e) => {
                    tracing::error!("Planner: the week wasn't sent: {e}");
                    (format!("The week wasn't sent: {e}"), true)
                }
            });
            // Show what's on the calendar now.
            self.load_planner_calendar();
        }
    }

    fn handle_planner_action(&mut self, action: PlannerAction) {
        match action {
            PlannerAction::None => {}
            PlannerAction::Back => self.navigate(Screen::Home),
            PlannerAction::WeekChanged => {
                if let Some(screen) = &mut self.planner_screen {
                    screen.status = None;
                }
                self.load_planner_calendar();
            }
            PlannerAction::Send => {
                let (Some(screen), Ok(sync)) = (&mut self.planner_screen, &self.sync) else {
                    return;
                };
                match screen.events(self.settings.rider.ftp_watts) {
                    Ok(events) => {
                        let days = week_dates(screen.monday);
                        tracing::info!("Sending {} planned rides to intervals.icu", events.len());
                        screen.sending = true;
                        screen.status = None;
                        self.send_job = Some(sync.add_workouts(days[0], days[6], events));
                    }
                    Err(e) => screen.status = Some((e, true)),
                }
            }
        }
    }

    fn handle_home_action(&mut self, action: HomeAction, ctx: &egui::Context) {
        match action {
            HomeAction::None => {}
            HomeAction::Go(screen) => self.navigate(screen),
            HomeAction::CloseMessage => {
                self.ftp_banner = None;
                self.update_ftp_banner(None);
            }
            HomeAction::NotNow(eftp_watts) => {
                let path = local_config_path();
                let local = LocalConfig {
                    declined_eftp_watts: Some(eftp_watts),
                    ..LocalConfig::load(&path)
                };
                if let Err(e) = local.save(&path) {
                    // It's asked again next time; nothing else is lost.
                    tracing::warn!("Could not remember the declined eFTP: {e}");
                }
                self.ftp_banner = None;
            }
            HomeAction::UseFtp(watts) => {
                let message = self.use_ftp(watts, ctx);
                self.update_ftp_banner(Some(message));
            }
            HomeAction::RidePlanned(ride) => self.get_planned(ride, true),
            HomeAction::LookAgain => self.refresh_planned(true),
        }
    }

    /// Make `watts` the rider's FTP: in `settings.toml`, the history and the screens.
    /// Returns what to tell the rider.
    fn use_ftp(&mut self, watts: u16, ctx: &egui::Context) -> String {
        let Some(folder) = &self.data_folder else {
            return "Choose a data folder first.".to_string();
        };
        let mut settings = match folder.load_settings() {
            Ok(settings) => settings,
            Err(e) => {
                tracing::error!("FTP not changed: {e}");
                return format!("Your FTP wasn't changed: {e}");
            }
        };
        let old = settings.rider.ftp_watts;
        settings.rider.ftp_watts = watts;
        if let Err(e) = folder.save_settings(&settings) {
            tracing::error!("FTP not changed: {e}");
            return format!("Your FTP wasn't changed: {e}");
        }
        tracing::info!("FTP {old} W -> {watts} W from intervals.icu eFTP");
        // Recorded before the settings are used, which would note it as a settings change.
        let history =
            folder.record_ftp(Local::now().date_naive(), watts, ftp_source::INTERVALS_EFTP);
        self.use_settings(settings, ctx);
        if let Err(e) = history {
            tracing::error!("FTP history: {e}");
            return format!(
                "Your FTP is now {watts} W (was {old} W), but the FTP history wasn't updated: {e}"
            );
        }
        format!("Your FTP is now {watts} W (was {old} W). Workouts use it from the next ride.")
    }

    /// Write the key map page to the data folder and open it in the browser.
    fn print_key_map(&mut self) {
        let Some(folder) = &self.data_folder else {
            return;
        };
        let status = match folder.write_key_map(&self.settings.keys) {
            Ok(path) => match open::that(&path) {
                Ok(()) => format!("Opened {} in the browser.", path.display()),
                Err(e) => format!("Wrote {}, but could not open it: {e}", path.display()),
            },
            Err(e) => format!("Could not write the key map: {e}"),
        };
        tracing::info!("{status}");
        self.settings_screen.key_map_status = Some(status);
    }
}

impl eframe::App for RustRideApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_sensor_events();
        self.poll_import(ctx);
        self.poll_planned();
        self.poll_planner();
        if self.current_screen == Screen::Home {
            self.refresh_eftp(false);
            // At the start and when the day changes; coming back to Home looks again too.
            let today = Local::now().date_naive();
            if self.planned_at.is_none_or(|(day, _)| day != today) {
                self.refresh_planned(false);
            }
        }
        self.poll_eftp();
        if self
            .trainer_task
            .as_ref()
            .is_some_and(TrainerTask::is_finished)
        {
            self.trainer_task = None;
        }

        if matches!(
            self.current_screen,
            Screen::Ride
                | Screen::RideSetup
                | Screen::SensorSetup
                | Screen::WorkoutLibrary
                | Screen::Uploads
        ) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        // The FTP estimate and the planner's calendar arrive on their own.
        if self.eftp_job.is_some() || self.calendar_job.is_some() || self.send_job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        // Upload statuses change on their own.
        if self.sync.as_ref().is_ok_and(SyncService::active)
            && matches!(
                self.current_screen,
                Screen::RideSummary | Screen::RideHistory
            )
        {
            ctx.request_repaint_after(Duration::from_secs(1));
        }

        // Cmd+, opens Settings and Cmd+[ goes back, except during a ride. Leaving the
        // builder or a changed Settings asks first, as Back and Esc do there.
        match shortcuts::take(ctx) {
            Some(Shortcut::Settings)
                if !matches!(
                    self.current_screen,
                    Screen::Ride | Screen::Builder | Screen::DataFolder | Screen::Settings
                ) =>
            {
                self.navigate(Screen::Settings);
            }
            Some(Shortcut::Back) => match self.current_screen {
                Screen::Ride | Screen::Home | Screen::DataFolder => {}
                Screen::Builder => {
                    if let Some(action) = self
                        .builder_screen
                        .as_mut()
                        .and_then(|builder| builder.request_close())
                    {
                        self.handle_builder_action(action, ctx);
                    }
                }
                _ => shortcuts::press_escape(ctx),
            },
            _ => {}
        }

        // The builder and Settings handle Esc themselves: they ask before dropping
        // unsaved changes.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !matches!(
                self.current_screen,
                Screen::Home
                    | Screen::Ride
                    | Screen::DataFolder
                    | Screen::Builder
                    | Screen::Settings
            )
        {
            self.navigate(Screen::Home);
        }

        // Quitting with an unsaved workout in the builder asks first.
        if ctx.input(|i| i.viewport().close_requested()) {
            if let Some(builder) = self
                .builder_screen
                .as_mut()
                .filter(|builder| builder.has_changes())
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                builder.confirm_quit = true;
                self.current_screen = Screen::Builder;
            }
        }

        egui::TopBottomPanel::top("top_panel").show(ctx, |ui| {
            ui.horizontal(|ui| {
                // The app name stays smaller than each screen's own heading.
                ui.label(egui::RichText::new("Indoor Ride").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("FTP {} W", self.settings.rider.ftp_watts));
                    ui.label(&self.settings.rider.name);
                });
            });
        });

        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("v{}", env!("CARGO_PKG_VERSION")));
                ui.separator();
                ui.label(&self.sensor_status);
                if self.sync.as_ref().is_ok_and(SyncService::busy) {
                    ui.separator();
                    ui.label("Uploading a ride…");
                }
                if let Some(folder) = &self.data_folder {
                    ui.separator();
                    middle_label(ui, &format!("Data folder: {}", folder.root().display()));
                }
            });
        });

        // The ride screen fills the window with its zone colour, so it keeps a thin edge.
        let margin = if self.current_screen == Screen::Ride {
            8
        } else {
            rustride::ui::theme::spacing::SCREEN_MARGIN
        };
        let frame = egui::Frame::central_panel(&ctx.style()).inner_margin(margin);
        egui::CentralPanel::default()
            .frame(frame)
            .show(ctx, |ui| match self.current_screen {
                Screen::DataFolder => {
                    if let DataFolderAction::Use(root) = self.data_folder_screen.show(ui) {
                        self.choose_data_folder(root, ctx);
                    }
                }
                Screen::Home => {
                    let action = HomeScreen::show(
                        ui,
                        self.ftp_banner.as_ref(),
                        self.workout_library_screen.planned.as_ref(),
                    );
                    self.handle_home_action(action, ctx);
                }
                Screen::Planner => {
                    let action = match &mut self.planner_screen {
                        Some(screen) => screen.show(ui),
                        None => PlannerAction::Back,
                    };
                    self.handle_planner_action(action);
                }
                Screen::SensorSetup => {
                    let action = self.sensor_setup_screen.show(ui);
                    self.handle_sensor_setup_action(action);
                }
                Screen::RideSetup => {
                    self.ride_setup_screen.trainer_connected = self.trainer_device.is_some();
                    let action = self.ride_setup_screen.show(ui);
                    self.handle_ride_setup_action(action);
                }
                Screen::Ride => self.show_ride(ui),
                Screen::Settings => match self.settings_screen.show(ui) {
                    SettingsAction::None => {}
                    SettingsAction::Save => {
                        let ai_was_on = self.ai.is_some();
                        if self.save_settings(ctx) {
                            if self.ai.is_some() && !ai_was_on {
                                // Stay, for the API key.
                                self.open_key_panel();
                            } else {
                                self.navigate(Screen::Home);
                            }
                        }
                    }
                    SettingsAction::Cancel => self.navigate(Screen::Home),
                    SettingsAction::PrintKeyMap => self.print_key_map(),
                    SettingsAction::SaveKey(key) => {
                        if let (Some(ai), Some(panel)) =
                            (&self.ai, &mut self.settings_screen.ai_key)
                        {
                            panel.start(KeyJob::Save(ai.save_key(key)));
                        }
                    }
                    SettingsAction::RemoveKey => {
                        if let (Some(ai), Some(panel)) =
                            (&self.ai, &mut self.settings_screen.ai_key)
                        {
                            panel.start(KeyJob::Remove(ai.remove_key()));
                        }
                    }
                },
                Screen::WorkoutLibrary => {
                    self.workout_library_screen.trainer_connected = self.trainer_device.is_some();
                    let action = self.workout_library_screen.show(ui);
                    self.handle_library_action(action);
                }
                Screen::RideHistory => {
                    let statuses = match &self.sync {
                        Ok(sync) => sync.statuses(),
                        Err(_) => HashMap::new(),
                    };
                    self.ride_history_screen.uploads = self
                        .ride_history_screen
                        .rides
                        .iter()
                        .map(|ride| short(statuses.get(&ride.path)))
                        .collect();
                    if let Some(action) = self.ride_history_screen.show(ui) {
                        self.handle_ride_history_action(action);
                    }
                }
                Screen::Uploads => {
                    let action = self.uploads_screen.show(ui);
                    self.handle_uploads_action(action);
                }
                Screen::Builder => {
                    let ai_on = self.ai.is_some();
                    let action = self.builder_screen.as_mut().and_then(|builder| {
                        builder.ai_on = ai_on;
                        builder.show(ui)
                    });
                    if self.builder_screen.is_none() {
                        self.navigate(Screen::WorkoutLibrary);
                    }
                    if let Some(action) = action {
                        self.handle_builder_action(action, ctx);
                    }
                }
                Screen::RideSummary => {
                    self.refresh_summary_uploads();
                    match self.ride_summary_screen.show(ui) {
                        Some(RideSummaryAction::Back) => self.navigate(Screen::RideHistory),
                        Some(RideSummaryAction::OpenFolder) => self.open_rides_folder(),
                        Some(RideSummaryAction::Upload) => {
                            if let Some(ride) = self.ride_summary_screen.ride.clone() {
                                let started = ride
                                    .summary
                                    .as_ref()
                                    .ok()
                                    .and_then(|s| s.started_at)
                                    .map(|at| at.with_timezone(&Utc));
                                if let Some(started) = started {
                                    self.upload_ride(&ride.path, &ride.title, started, None);
                                }
                            }
                        }
                        None => {}
                    }
                }
            });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // End the ride (a low target, then Reset), save it, make sure the trainer task
        // has released the trainer, then disconnect so the trainer is free for other apps.
        let ride = self.ride.take();
        let trainer_task = self.trainer_task.take();
        let folder = self.data_folder.clone();
        let manager = self.sensor_manager.clone();
        let sync = self.sync.clone().ok();
        let uploads = sync.clone();
        self.tokio_runtime.block_on(async move {
            if let Some(ride) = ride {
                if ride.save == SaveStatus::NotYet {
                    tracing::info!("Ending the ride on exit");
                    match tokio::time::timeout(RIDE_END_TIMEOUT, ride.handle.end_and_wait()).await {
                        Ok(finished) => {
                            let save = save_ride(folder.as_ref(), &ride.title, finished.as_ref());
                            tracing::info!("Ride on exit: {save:?}");
                            if let (SaveStatus::Saved(path), Some(sync)) = (&save, &uploads) {
                                let summary = load_ride(Path::new(path)).summary.ok();
                                if let Some(started) =
                                    ride_start(summary.as_ref(), finished.as_ref())
                                {
                                    sync.upload_ride(
                                        Path::new(path),
                                        &ride.title,
                                        started,
                                        started.with_timezone(&Local).date_naive(),
                                        ride.paired_event_id,
                                    );
                                }
                            }
                        }
                        Err(_) => tracing::error!(
                            "The ride did not end within {RIDE_END_TIMEOUT:?}; not saved"
                        ),
                    }
                }
            }
            if let Some(task) = trainer_task {
                // Waits for the release, bounded by the task's own timeout.
                task.stop().await;
            }
            if tokio::time::timeout(SHUTDOWN_TIMEOUT, async move {
                manager.lock().await.shutdown().await;
            })
            .await
            .is_err()
            {
                tracing::warn!("Sensors did not disconnect within {SHUTDOWN_TIMEOUT:?}");
            }
        });
        // The trainer is free; give an upload in progress a moment to finish.
        if let Some(sync) = sync {
            if sync.busy() {
                tracing::info!("Waiting for uploads before closing");
                if !sync.wait_idle(UPLOAD_EXIT_WAIT) {
                    tracing::warn!("Uploads not finished; they carry on at the next start");
                }
            }
        }
    }
}

fn local_config_path() -> PathBuf {
    get_data_dir().join(LOCAL_FILE)
}

/// Open (and if needed create) the data folder, starting a new `settings.toml` from the
/// old rider profile.
/// The AI features, if they're on in `settings`.
fn start_ai(settings: &Settings, runtime: &tokio::runtime::Runtime) -> Option<Ai> {
    if !settings.ai.enabled {
        return None;
    }
    match Ai::start(&settings.ai, runtime.handle().clone()) {
        Ok(ai) => {
            tracing::info!("AI features on, model {}", settings.ai.model);
            Some(ai)
        }
        Err(e) => {
            tracing::error!("The AI features couldn't start: {e}");
            None
        }
    }
}

/// The sync service. Its queue lives in the app-data folder, so it starts without a data
/// folder; with both services off it sends nothing.
fn start_sync(
    settings: &Settings,
    runtime: &tokio::runtime::Runtime,
) -> Result<SyncService, String> {
    SyncService::start(&get_data_dir(), settings, runtime.handle().clone()).map_err(|e| {
        tracing::error!("Uploads couldn't start: {e}");
        e
    })
}

/// When a saved ride started: from its file (so the id the services know it by is the
/// same as when it's uploaded again from History), or else from the recording.
fn ride_start(
    summary: Option<&rustride::recording::fit_summary::RideSummary>,
    finished: Option<&FinishedRide>,
) -> Option<DateTime<Utc>> {
    summary
        .and_then(|s| s.started_at)
        .map(|at| at.with_timezone(&Utc))
        .or_else(|| finished.map(|f| f.ride.started_at.trunc_subsecs(0)))
}

fn open_data_folder(root: &Path) -> Result<(DataFolder, Settings), String> {
    match DataFolder::open(root, || first_settings(&get_data_dir())) {
        Ok(opened) => {
            tracing::info!("Data folder: {}", root.display());
            Ok(opened)
        }
        Err(e) => {
            tracing::error!("{e}");
            Err(e.to_string())
        }
    }
}

/// Write a finished ride to `rides/`.
fn save_ride(
    folder: Option<&DataFolder>,
    title: &str,
    finished: Option<&FinishedRide>,
) -> SaveStatus {
    let Some(finished) = finished else {
        return SaveStatus::NothingRecorded;
    };
    let Some(folder) = folder else {
        return SaveStatus::Failed("there is no data folder".to_string());
    };
    match save_ride_file(
        folder,
        &finished.ride,
        &finished.samples,
        &finished.clock_stops,
        &finished.lap_ends,
        title,
    ) {
        Ok(Some(path)) => {
            tracing::info!("Ride saved to {}", path.display());
            SaveStatus::Saved(path.display().to_string())
        }
        Ok(None) => SaveStatus::NothingRecorded,
        Err(e) => {
            tracing::error!("Ride not saved: {e}");
            SaveStatus::Failed(e.to_string())
        }
    }
}
