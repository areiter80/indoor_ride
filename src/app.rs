//! Application shell: owns the long-lived services and routes between screens.
//!
//! Screens render state and return what the user asked for; this file turns those
//! requests into calls on the sensor manager and the database. Ride control (ERG,
//! recording, the workout engine) arrives in Phase 1 as a separate ride controller.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam::channel::Receiver;
use eframe::egui;
use tokio::sync::Mutex as TokioMutex;

use rustride::metrics::MetricsCalculator;
use rustride::recording::types::RecordingStatus;
use rustride::sensors::types::{ConnectionState, SensorEvent};
use rustride::sensors::SensorManager;
use rustride::storage::config::{get_data_dir, UserProfile};
use rustride::storage::Database;
use rustride::ui::screens::{
    HomeScreen, RideScreen, Screen, SensorSetupAction, SensorSetupScreen, SettingsAction,
    SettingsScreen,
};
use rustride::ui::theme::Theme;

/// How long `on_exit` waits for sensors to disconnect.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

/// Main application state.
pub struct RustRideApp {
    current_screen: Screen,
    theme: Theme,
    profile: UserProfile,
    database: Option<Database>,
    tokio_runtime: Arc<tokio::runtime::Runtime>,
    sensor_manager: Arc<TokioMutex<SensorManager>>,
    sensor_event_rx: Option<Receiver<SensorEvent>>,
    /// Short status line for the bottom bar
    sensor_status: String,
    /// Device IDs of sensors that are currently connected
    connected_devices: Vec<String>,
    metrics_calculator: MetricsCalculator,
    sensor_setup_screen: SensorSetupScreen,
    ride_screen: RideScreen,
    settings_screen: SettingsScreen,
    /// When the ride clock last advanced
    last_tick: Instant,
}

impl RustRideApp {
    /// Create the app: open the database, load the profile and start Bluetooth.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let database = open_database();
        let profile = database
            .as_ref()
            .and_then(|db| match db.get_or_create_default_user() {
                Ok(profile) => Some(profile),
                Err(e) => {
                    tracing::error!("Failed to load the rider profile: {e}");
                    None
                }
            })
            .unwrap_or_default();

        let theme = Theme::from(profile.theme);
        cc.egui_ctx.set_visuals(theme.visuals());

        let tokio_runtime =
            Arc::new(tokio::runtime::Runtime::new().expect("Failed to create the tokio runtime"));

        let mut sensor_manager = SensorManager::with_defaults();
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

        let mut ride_screen = RideScreen::new();
        ride_screen.set_ftp(profile.ftp);

        Self {
            current_screen: Screen::Home,
            theme,
            metrics_calculator: MetricsCalculator::new(profile.ftp),
            settings_screen: SettingsScreen::new(profile.clone()),
            profile,
            database,
            tokio_runtime,
            sensor_manager: Arc::new(TokioMutex::new(sensor_manager)),
            sensor_event_rx,
            sensor_status,
            connected_devices: Vec::new(),
            sensor_setup_screen: SensorSetupScreen::new(),
            ride_screen,
            last_tick: Instant::now(),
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

    /// Drain sensor events and apply them to the screens.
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
                SensorEvent::Data(reading) => {
                    if self.current_screen == Screen::Ride && !self.ride_screen.is_paused {
                        self.metrics_calculator.process(&reading);
                        self.ride_screen.metrics = self.metrics_calculator.get_aggregated();
                    }
                }
                SensorEvent::ScanStarted => self.sensor_setup_screen.set_scanning(true),
                SensorEvent::ScanStopped => self.sensor_setup_screen.set_scanning(false),
                SensorEvent::DevicesSeen(count) => self.sensor_setup_screen.set_devices_seen(count),
                SensorEvent::TrainerInfo { device_id, info } => {
                    tracing::info!("Trainer {device_id} connected");
                    self.sensor_setup_screen.set_trainer_report(info.report());
                }
                SensorEvent::Error(err) => {
                    tracing::error!("Sensor error: {err}");
                    self.sensor_status = format!("Sensor error: {err}");
                }
            }
        }
    }

    /// Advance the ride clock once per second while riding.
    fn update_ride_time(&mut self) {
        let riding = self.current_screen == Screen::Ride
            && !self.ride_screen.is_paused
            && self.ride_screen.recording_status == RecordingStatus::Recording;
        let now = Instant::now();
        if !riding {
            self.last_tick = now;
            return;
        }
        while now.duration_since(self.last_tick) >= Duration::from_secs(1) {
            self.ride_screen.elapsed_seconds += 1;
            self.last_tick += Duration::from_secs(1);
        }
    }

    fn navigate(&mut self, screen: Screen) {
        tracing::debug!("Navigating from {:?} to {:?}", self.current_screen, screen);
        if screen == Screen::Ride && self.current_screen != Screen::Ride {
            self.metrics_calculator.reset();
            self.ride_screen = RideScreen::new();
            self.ride_screen.set_ftp(self.profile.ftp);
            self.ride_screen.start_free_ride();
            self.last_tick = Instant::now();
        }
        self.current_screen = screen;
    }

    fn save_settings(&mut self, ctx: &egui::Context) {
        let profile = self.settings_screen.profile();
        if let Some(db) = &self.database {
            if let Err(e) = db.update_user(&profile) {
                tracing::error!("Failed to save the rider profile: {e}");
                self.sensor_status = format!("Settings not saved: {e}");
                return;
            }
        }
        self.settings_screen.mark_saved();
        self.metrics_calculator.set_ftp(profile.ftp);
        self.ride_screen.set_ftp(profile.ftp);
        self.theme = Theme::from(profile.theme);
        ctx.set_visuals(self.theme.visuals());
        self.profile = profile;
    }

    /// A screen that isn't wired up yet.
    fn placeholder(&mut self, ui: &mut egui::Ui, title: &str, phase: &str) {
        ui.heading(title);
        ui.label(format!("Not wired up yet ({phase})."));
        if ui.button("Back to Home").clicked() {
            self.navigate(Screen::Home);
        }
    }
}

impl eframe::App for RustRideApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_sensor_events();
        self.update_ride_time();

        if matches!(self.current_screen, Screen::Ride | Screen::SensorSetup) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !matches!(self.current_screen, Screen::Home | Screen::Ride)
        {
            self.navigate(Screen::Home);
        }

        egui::TopBottomPanel::top("top_panel").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Indoor Ride");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("FTP {} W", self.profile.ftp));
                    ui.label(&self.profile.name);
                });
            });
        });

        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("v{}", env!("CARGO_PKG_VERSION")));
                ui.separator();
                ui.label(&self.sensor_status);
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.current_screen {
            Screen::Home => {
                if let Some(next) = HomeScreen::show(ui) {
                    self.navigate(next);
                }
            }
            Screen::SensorSetup => {
                let action = self.sensor_setup_screen.show(ui);
                self.handle_sensor_setup_action(action);
            }
            Screen::Ride => {
                if let Some(next) = self.ride_screen.show(ui) {
                    self.navigate(next);
                }
            }
            Screen::Settings => match self.settings_screen.show(ui) {
                SettingsAction::None => {}
                SettingsAction::Save => {
                    self.save_settings(ctx);
                    self.navigate(Screen::Home);
                }
                SettingsAction::Cancel => self.navigate(Screen::Home),
            },
            Screen::WorkoutLibrary => self.placeholder(ui, "Workout Library", "Phase 2"),
            Screen::RideSummary => self.placeholder(ui, "Ride Summary", "Phase 1"),
            Screen::RideHistory => self.placeholder(ui, "Ride History", "Phase 4"),
            Screen::RideDetail => self.placeholder(ui, "Ride Detail", "Phase 4"),
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Disconnect sensors so the trainer is free for other apps. The app doesn't
        // control the trainer yet; Phase 1 adds the low-target-then-Reset release here.
        let manager = self.sensor_manager.clone();
        let result = self.tokio_runtime.block_on(async move {
            tokio::time::timeout(SHUTDOWN_TIMEOUT, async move {
                manager.lock().await.shutdown().await;
            })
            .await
        });
        if result.is_err() {
            tracing::warn!("Sensors did not disconnect within {SHUTDOWN_TIMEOUT:?}");
        }
    }
}

/// Open the local database in the app-data folder, or run without one.
fn open_database() -> Option<Database> {
    let data_dir = get_data_dir();
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        tracing::error!("Failed to create {}: {e}", data_dir.display());
        return None;
    }
    let path = data_dir.join("rustride.db");
    match Database::open(&path) {
        Ok(db) => {
            tracing::info!("Opened database at {}", path.display());
            Some(db)
        }
        Err(e) => {
            tracing::error!("Failed to open the database: {e}");
            None
        }
    }
}
