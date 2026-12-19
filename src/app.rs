//! Main application state and egui integration.
//!
//! T042: Create App struct with egui state
//! T044: Implement screen navigation state machine
//! T050: Wire sensor data to UI via crossbeam channel
//! T157: Implement crash recovery prompt on startup
//! T043: Integrate achievement tracking into ride completion flow
//! T050: Start companion server on desktop app launch if enabled in config
//! T018: Integrate VoiceEngine for voice control during app lifecycle

use eframe::egui;

use crossbeam::channel::Receiver;
use rustride::accessibility::FocusManager;
use rustride::achievements::{
    AchievementTracker, AllCheckers, CumulativeStats, DefaultAchievementTracker, NotificationQueue,
    RideMetrics,
};
use rustride::audio::{AudioEngine, DefaultAudioEngine, TtsProvider};
use rustride::companion::CompanionServer;
use rustride::hid::{
    load_hid_config_from_db, save_hid_config_to_db, ButtonInputHandler, ButtonMapping,
    DefaultButtonInputHandler, DefaultHidDeviceManager, ExecutorEvent, HidConfig, HidDeviceManager,
    HidInputReader, NavigationTarget,
};
use rustride::integrations::mqtt::{
    load_fan_profiles, DefaultFanController, DefaultMqttClient, FanController, FanProfile,
    MqttClient, MqttConfig,
};
use rustride::integrations::streaming::{
    DefaultPinAuthenticator, DefaultStreamingServer, PinAuthenticator, StreamingConfig,
    StreamingMetrics, StreamingServer,
};
use rustride::integrations::sync::oauth::{
    CredentialStore, DefaultOAuthHandler, KeyringCredentialStore, OAuthConfig, OAuthHandler,
};
use rustride::integrations::sync::{GarminClient, GarminUserProfile, PlatformConfig, SyncPlatform};
use rustride::metrics::MetricsCalculator;
use rustride::onboarding::OnboardingState;
use rustride::recording::RideRecorder;
use rustride::sensors::types::{ConnectionState, SensorEvent};
use rustride::sensors::{
    CadenceFusion, DefaultInclineController, FusionMode, InclineConfig, InclineController,
    SensorFusion, SensorFusionConfig, SensorManager,
};
#[cfg(feature = "voice-control")]
use rustride::storage::config::VoiceControlSettings;
use rustride::storage::config::{get_data_dir, AppConfig, UserProfile};
use rustride::storage::{Database, HardwareStore};
use rustride::ui::screens::{
    AnalyticsScreen, AvatarScreen, FanControlAction, GarminConnectionState, GarminSettingsAction,
    GarminSettingsScreen, HomeScreen, OnboardingScreen, RideScreen, RideView, Screen,
    SensorSetupScreen, SettingsScreen, WorldSelectScreen,
};
use rustride::ui::theme::Theme;
use rustride::ui::widgets::AchievementNotificationWidget;
#[cfg(feature = "voice-control")]
use rustride::voice::{
    ExecutorContext, ModelState, VoiceCommandExecutor, VoiceEngine, VoiceEngineEvent,
    VoiceEngineState, VoiceFeedback, VoiceFeedbackConfig, VoiceFeedbackEvent, VoskModelManager,
};
use rustride::workouts::WorkoutEngine;
use rustride::world::physics::GradientController;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex as TokioMutex;
use uuid::Uuid;

/// Crash recovery dialog state.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum RecoveryState {
    /// No recovery data or already handled
    None,
    /// Recovery data found, showing prompt
    Pending {
        /// Timestamp of the recovered ride
        timestamp: String,
        /// Duration of the recovered ride
        duration: String,
        /// Number of samples in the recovered ride
        sample_count: usize,
    },
    /// User chose to recover
    Recovering,
    /// User chose to discard
    Discarding,
}

/// Main application state.
pub struct RustRideApp {
    /// Current screen
    current_screen: Screen,
    /// UI theme
    theme: Theme,
    /// User profile
    profile: UserProfile,
    /// Application configuration
    _config: AppConfig,
    /// Sensor manager (wrapped for async access)
    sensor_manager: Arc<TokioMutex<SensorManager>>,
    /// Tokio runtime for async operations
    tokio_runtime: Arc<tokio::runtime::Runtime>,
    /// Workout engine
    _workout_engine: WorkoutEngine,
    /// Ride recorder
    _ride_recorder: RideRecorder,
    /// Metrics calculator
    metrics_calculator: MetricsCalculator,
    /// Audio engine for voice alerts and sound effects (Hardware Integration)
    audio_engine: Arc<DefaultAudioEngine>,
    /// Sensor setup screen state
    sensor_setup_screen: SensorSetupScreen,
    /// Ride screen state
    ride_screen: RideScreen,
    /// World selection screen state
    world_select_screen: WorldSelectScreen,
    /// Avatar customization screen state
    avatar_screen: AvatarScreen,
    /// Analytics screen state
    analytics_screen: AnalyticsScreen,
    /// Settings screen state
    settings_screen: SettingsScreen,
    /// Garmin Connect settings screen state
    garmin_settings_screen: GarminSettingsScreen,
    /// T043: Incline/slope mode controller
    incline_controller: DefaultInclineController,
    /// T043: Gradient controller for route-based resistance
    gradient_controller: GradientController,
    /// T071: MQTT client for smart home integration (reserved for future use)
    #[allow(dead_code)]
    mqtt_client: Arc<DefaultMqttClient>,
    /// T071: Fan controller for zone-based fan speed control
    fan_controller: Arc<DefaultFanController<DefaultMqttClient>>,
    /// T071: MQTT configuration
    mqtt_config: MqttConfig,
    /// T080: Streaming server for external displays
    streaming_server: Arc<DefaultStreamingServer>,
    /// T080: Streaming configuration
    streaming_config: StreamingConfig,
    /// T091: HID device manager for USB buttons/Stream Deck (reserved for future use)
    #[allow(dead_code)]
    hid_device_manager: Arc<DefaultHidDeviceManager>,
    /// T091: Button input handler for mapping
    button_input_handler: Arc<DefaultButtonInputHandler>,
    /// T091: HID input reader for reading button presses from devices
    hid_input_reader: Arc<HidInputReader>,
    /// T091: Executor event receiver for UI navigation actions
    executor_event_rx: Option<tokio::sync::broadcast::Receiver<ExecutorEvent>>,
    /// Sensor event receiver
    sensor_event_rx: Option<Receiver<SensorEvent>>,
    /// Last UI update time
    last_update: Instant,
    /// Sensor status for status bar
    sensor_status: String,
    /// Number of connected sensors
    connected_sensor_count: usize,
    /// Crash recovery state
    recovery_state: RecoveryState,
    /// T135: Cadence sensor fusion for multi-source cadence
    cadence_fusion: CadenceFusion,
    /// T135: Track primary cadence sensor ID
    primary_cadence_sensor: Option<uuid::Uuid>,
    /// T135: Track secondary cadence sensor ID
    secondary_cadence_sensor: Option<uuid::Uuid>,
    /// T029: Focus manager for keyboard navigation
    focus_manager: FocusManager,
    /// T059: Onboarding screen for first-time user experience
    onboarding_screen: OnboardingScreen,
    /// T043: Achievement tracker for gamification
    achievement_tracker: DefaultAchievementTracker,
    /// T043: Achievement notification queue
    achievement_notification_queue: NotificationQueue,
    /// T043: Achievement notification widget
    achievement_notification_widget: AchievementNotificationWidget,
    /// T043: Achievement checker for ride completion
    achievement_checker: AllCheckers,
    /// T043: Cumulative stats for lifetime achievements
    cumulative_stats: CumulativeStats,
    /// T043: User ID for achievement tracking
    user_id: Uuid,
    /// T091: Database connection for persistent storage
    database: Option<Database>,
    /// T071/4.3: Pending MQTT connection test task handle
    pending_mqtt_test:
        Option<tokio::task::JoinHandle<rustride::integrations::mqtt::MqttTestResult>>,
    /// T012/6.3: Pending fan test task handle
    pending_fan_test: Option<tokio::task::JoinHandle<rustride::integrations::mqtt::FanTestResult>>,
    /// T050: Mobile companion app server for remote control and metrics
    companion_server: Option<Arc<CompanionServer>>,

    /// T016: OAuth handler for Garmin Connect and other platforms
    oauth_handler: Arc<DefaultOAuthHandler>,
    /// T016: Pending Garmin Connect OAuth connection task
    pending_garmin_oauth: Option<tokio::task::JoinHandle<Result<String, String>>>,
    /// T016/5.3: Pending Garmin Connect disconnect task
    pending_garmin_disconnect: Option<tokio::task::JoinHandle<Result<(), String>>>,
    /// T016/5.5: Credential store for checking Garmin connection status
    credential_store: Arc<KeyringCredentialStore>,
    /// T016/5.5: Pending Garmin profile fetch task
    pending_garmin_profile: Option<tokio::task::JoinHandle<Result<GarminUserProfile, String>>>,
    /// T016/5.5: Track Garmin pending uploads count (in-memory cache)
    garmin_pending_uploads: usize,
    /// T016/5.5: Track Garmin last sync timestamp (in-memory cache)
    garmin_last_sync: Option<String>,

    /// T018: Voice recognition engine for hands-free workout control
    #[cfg(feature = "voice-control")]
    voice_engine: Option<Arc<VoiceEngine>>,

    /// T018: Voice feedback system for audio confirmation of commands
    #[cfg(feature = "voice-control")]
    voice_feedback: Option<Arc<VoiceFeedback>>,

    /// T018: Voice command executor for mapping commands to actions
    #[cfg(feature = "voice-control")]
    voice_command_executor: VoiceCommandExecutor,

    /// T018: Voice engine event receiver for processing events
    #[cfg(feature = "voice-control")]
    voice_event_rx: Option<tokio::sync::broadcast::Receiver<VoiceEngineEvent>>,

    /// T018: Flag to pause voice recognition during audio playback
    #[cfg(feature = "voice-control")]
    voice_paused_for_audio: bool,
}

impl RustRideApp {
    /// Create a new application instance.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Load configuration
        let config = rustride::storage::config::load_config().unwrap_or_default();

        // Create default profile
        let profile = UserProfile::default();

        // T043: Generate or load user ID for achievement tracking
        // In a full implementation, this would be loaded from the database
        let user_id = Uuid::new_v4();

        // Set up theme
        let theme = Theme::Dark;
        cc.egui_ctx.set_visuals(theme.visuals());

        // Note: Using default egui fonts for now
        // Custom fonts can be configured later if needed

        // Create tokio runtime for async operations (BLE, ANT+, etc.)
        let tokio_runtime = Arc::new(
            tokio::runtime::Runtime::new()
                .expect("Failed to create tokio runtime for async operations"),
        );

        // Create and initialize sensor manager
        let mut sensor_manager = SensorManager::with_defaults();
        let sensor_event_rx = Some(sensor_manager.event_receiver());

        // Initialize BLE adapter asynchronously
        let rt = tokio_runtime.clone();
        let init_result = rt.block_on(async { sensor_manager.initialize().await });

        if let Err(e) = init_result {
            tracing::error!(
                "Failed to initialize BLE adapter: {}. Bluetooth sensors will not be available.",
                e
            );
            tracing::info!("Please check that Bluetooth is enabled on your system and that the application has permission to access it.");
        } else {
            tracing::info!("BLE adapter initialized successfully");

            // Try to initialize ANT+ support (optional)
            if let Err(e) = rt.block_on(async { sensor_manager.initialize_ant().await }) {
                tracing::warn!(
                    "Failed to initialize ANT+ support: {}. ANT+ sensors will not be available.",
                    e
                );
            }
        }

        let sensor_manager = Arc::new(TokioMutex::new(sensor_manager));

        let workout_engine = WorkoutEngine::new();
        let ride_recorder = RideRecorder::with_defaults();
        let metrics_calculator = MetricsCalculator::new(profile.ftp);

        // Initialize audio engine (Hardware Integration)
        // Use audio config from loaded AppConfig for persistence
        let audio_engine = Arc::new(DefaultAudioEngine::new(config.audio.clone()));
        if let Err(e) = audio_engine.initialize() {
            tracing::warn!("Failed to initialize audio engine: {}", e);
        }

        // Check for crash recovery data
        let recovery_state = if ride_recorder.has_recovery_data() {
            // In a real implementation, we'd get the actual recovery data here
            tracing::info!("Found crash recovery data from previous session");
            RecoveryState::Pending {
                timestamp: "Unknown".to_string(),
                duration: "Unknown".to_string(),
                sample_count: 0,
            }
        } else {
            RecoveryState::None
        };

        // Initialize incline controller with default config
        let incline_config = InclineConfig {
            rider_weight_kg: profile.weight_kg,
            ..InclineConfig::default()
        };
        let incline_controller = DefaultInclineController::new(incline_config.clone());
        let gradient_controller = GradientController::new();

        // T071: Initialize MQTT client and fan controller
        // Load MQTT config from AppConfig for persistence (T012/5.3)
        let mqtt_config = config.mqtt.clone();
        let mqtt_client = Arc::new(DefaultMqttClient::new());
        let fan_controller = Arc::new(DefaultFanController::new(mqtt_client.clone()));

        // T080: Initialize streaming server for external displays
        let streaming_config = StreamingConfig::default();
        let pin_auth: Arc<dyn PinAuthenticator> = Arc::new(DefaultPinAuthenticator::new(
            streaming_config.pin_expiry_minutes,
        ));
        let streaming_server = Arc::new(DefaultStreamingServer::new(pin_auth));

        // T091: Initialize database for HID config persistence
        let db_path = get_data_dir().join("rustride.db");
        let database = match Database::open(&db_path) {
            Ok(db) => {
                tracing::info!("Opened database at {:?}", db_path);
                Some(db)
            }
            Err(e) => {
                tracing::error!(
                    "Failed to open database: {}. HID config will not persist.",
                    e
                );
                None
            }
        };

        // T091: Initialize HID device manager and button input handler
        // Load HID config from database if available
        let hid_config = if let Some(ref db) = database {
            let store = HardwareStore::new(db.connection());
            load_hid_config_from_db(&store, &user_id)
        } else {
            HidConfig::default()
        };

        let hid_device_manager = Arc::new(DefaultHidDeviceManager::new(hid_config.clone()));
        let button_input_handler = Arc::new(DefaultButtonInputHandler::new());

        // T091: Create HID input reader with device handles and button handler
        // This enables the button handler to receive real button presses from devices
        let hid_input_reader = Arc::new(
            HidInputReader::new(hid_device_manager.device_handles())
                .with_button_handler(button_input_handler.clone()),
        );

        // T091: Start the HID input reader background task
        {
            let reader = hid_input_reader.clone();
            let rt = tokio_runtime.clone();
            rt.spawn(async move {
                if let Err(e) = reader.start().await {
                    tracing::error!("Failed to start HID input reader: {}", e);
                } else {
                    tracing::info!("HID input reader started");
                }
            });
        }

        // T091: Register loaded button mappings with the handler and open enabled devices
        for device_config in &hid_config.devices {
            if device_config.enabled {
                let mappings: Vec<ButtonMapping> = device_config
                    .mappings
                    .iter()
                    .map(|m| {
                        ButtonMapping::new(device_config.device_id, m.button_code, m.action.clone())
                    })
                    .collect();
                if !mappings.is_empty() {
                    button_input_handler.register_mappings(&device_config.device_id, mappings);
                    tracing::info!(
                        "Loaded {} button mappings for device {}",
                        device_config.mappings.len(),
                        device_config.name
                    );
                }

                // Open enabled devices and register with input reader
                let device_id = device_config.device_id;
                let vendor_id = device_config.vendor_id;
                let product_id = device_config.product_id;
                let device_name = device_config.name.clone();
                let manager = hid_device_manager.clone();
                let reader = hid_input_reader.clone();
                let rt = tokio_runtime.clone();

                rt.spawn(async move {
                    // First try to scan for the device to ensure it's in the device list
                    manager.scan_devices();

                    match manager.open_device(&device_id).await {
                        Ok(()) => {
                            tracing::info!("Opened enabled device {} at startup", device_name);
                            reader.register_device(device_id, vendor_id, product_id).await;
                        }
                        Err(e) => {
                            tracing::debug!("Could not open device {} at startup: {} (device may not be connected)", device_name, e);
                        }
                    }
                });
            }
        }

        // T012/5.3: Load fan profiles from database if available
        // Fall back to default profile if database is not available or no profiles exist
        let fan_profiles: Vec<FanProfile> = if let Some(ref db) = database {
            let store = HardwareStore::new(db.connection());
            match load_fan_profiles(&store, &user_id) {
                Ok(profiles) if !profiles.is_empty() => {
                    tracing::info!("Loaded {} fan profile(s) from database", profiles.len());
                    profiles
                }
                Ok(_) => {
                    tracing::debug!("No fan profiles in database, using default");
                    vec![FanProfile::default()]
                }
                Err(e) => {
                    tracing::warn!(
                        "Failed to load fan profiles from database: {}. Using default.",
                        e
                    );
                    vec![FanProfile::default()]
                }
            }
        } else {
            tracing::debug!("Database not available, using default fan profile");
            vec![FanProfile::default()]
        };
        fan_controller.configure(fan_profiles);

        // T091: Create executor event channel for UI navigation actions
        // The executor_event_rx will be set when the action executor is created
        // For now, create a placeholder channel that can receive navigation events
        let (executor_event_tx, executor_event_rx) =
            tokio::sync::broadcast::channel::<ExecutorEvent>(100);
        drop(executor_event_tx); // Drop sender for now - will be replaced with actual executor integration

        // T135: Initialize cadence sensor fusion
        let fusion_config = SensorFusionConfig::default();
        let cadence_fusion = CadenceFusion::with_config(fusion_config);

        // T029: Initialize focus manager for keyboard navigation
        let focus_manager = FocusManager::new();

        // T050: Initialize and start companion server if enabled in config
        let companion_server = if config.companion.enabled {
            let server = Arc::new(CompanionServer::new(config.companion.clone()));
            let rt = tokio_runtime.clone();
            let server_clone = Arc::clone(&server);

            // Start the companion server asynchronously
            rt.spawn(async move {
                match server_clone.start().await {
                    Ok(()) => {
                        if let Some(url) = server_clone.get_url() {
                            tracing::info!(
                                "Companion server started on {} (PIN required: {})",
                                url,
                                server_clone.config().require_pin
                            );
                        }
                    }
                    Err(e) => {
                        tracing::error!("Failed to start companion server: {}", e);
                        // The server will remain in a non-running state
                        // User can check settings screen for status
                    }
                }
            });

            Some(server)
        } else {
            tracing::debug!("Companion server is disabled in config");
            None
        };

        // T016/5.5: Initialize credential store for checking stored OAuth tokens
        let credential_store = Arc::new(KeyringCredentialStore::new("RustRide"));

        // T016: Initialize OAuth handler for Garmin Connect and other sync platforms
        // Uses port 8888 for OAuth callback server (standard for desktop OAuth)
        let oauth_handler = Arc::new(DefaultOAuthHandler::new(8888));

        // Configure Garmin Connect OAuth (credentials from environment or config)
        // In production, these would come from app configuration or environment variables
        let garmin_client_id = std::env::var("GARMIN_CLIENT_ID").unwrap_or_else(|_| String::new());
        let garmin_client_secret = std::env::var("GARMIN_CLIENT_SECRET").ok();

        if !garmin_client_id.is_empty() {
            let oauth_handler_clone = oauth_handler.clone();
            tokio_runtime.spawn(async move {
                oauth_handler_clone
                    .configure(
                        SyncPlatform::GarminConnect,
                        OAuthConfig {
                            client_id: garmin_client_id,
                            client_secret: garmin_client_secret,
                            redirect_uri: "http://localhost:8888/callback".to_string(),
                            scopes: vec![],
                        },
                    )
                    .await;
                tracing::info!("Garmin Connect OAuth configured");
            });
        } else {
            tracing::debug!("Garmin Connect OAuth not configured (GARMIN_CLIENT_ID not set)");
        }

        // T018: Initialize voice control engine if feature enabled and voice control is active
        #[cfg(feature = "voice-control")]
        let (voice_engine, voice_feedback, voice_event_rx) = {
            let voice_settings =
                VoiceControlSettings::from_accessibility(&config.preferences.accessibility);

            if voice_settings.is_active() {
                // Check if Vosk model is ready
                let model_manager = VoskModelManager::new();

                if model_manager.state() == ModelState::Ready {
                    let model_path = model_manager.model_path();

                    // Create engine config based on settings
                    let engine_config =
                        VoiceEngine::config_from_settings(&model_path, voice_settings.activation);

                    match VoiceEngine::new(engine_config) {
                        Ok(engine) => {
                            // Subscribe to events before starting
                            let event_rx = engine.subscribe();

                            // Initialize the engine
                            if let Err(e) = engine.initialize() {
                                tracing::error!("Failed to initialize voice engine: {}", e);
                                (None, None, None)
                            } else {
                                // Start listening
                                if let Err(e) = engine.start() {
                                    tracing::error!("Failed to start voice engine: {}", e);
                                    (None, None, None)
                                } else {
                                    tracing::info!(
                                        "Voice engine started with activation mode: {}",
                                        voice_settings.activation
                                    );

                                    let engine = Arc::new(engine);

                                    // Create voice feedback system with TTS support
                                    let feedback_config = VoiceFeedbackConfig::default();
                                    let feedback = VoiceFeedback::with_tts_and_config(
                                        audio_engine.audio_backend_arc(),
                                        audio_engine.tts_provider_arc(),
                                        feedback_config,
                                    );
                                    let feedback = Arc::new(feedback);

                                    (Some(engine), Some(feedback), Some(event_rx))
                                }
                            }
                        }
                        Err(e) => {
                            tracing::error!("Failed to create voice engine: {}", e);
                            (None, None, None)
                        }
                    }
                } else {
                    tracing::info!(
                        "Voice control enabled but Vosk model not ready (state: {:?}). \
                         Download model from Settings to enable voice control.",
                        model_manager.state()
                    );
                    (None, None, None)
                }
            } else {
                tracing::debug!("Voice control is disabled in settings");
                (None, None, None)
            }
        };

        #[cfg(feature = "voice-control")]
        let voice_command_executor = VoiceCommandExecutor::new();

        // T059: Initialize onboarding screen and check if it should be shown
        // In a real implementation, we'd load the onboarding state from storage
        let onboarding_state = load_onboarding_state();
        let onboarding_screen = OnboardingScreen::from_wizard(
            rustride::onboarding::OnboardingWizard::from_state(onboarding_state.clone()),
        );

        // Determine starting screen based on onboarding state
        let start_screen = if onboarding_screen.should_show() {
            Screen::Onboarding
        } else {
            Screen::Home
        };

        // Initialize settings screen with profile and HID config
        let mut settings_screen = SettingsScreen::new(profile.clone());
        settings_screen.set_incline_config(incline_config);
        settings_screen.set_hid_config(hid_config);
        // Set companion config for settings display
        settings_screen.set_companion_config(config.companion.clone());

        // T016/5.5: Initialize Garmin settings screen and check for stored credentials
        let mut garmin_settings_screen = GarminSettingsScreen::new();

        // Check if Garmin credentials are already stored (user previously connected)
        let has_garmin_credentials = credential_store.has_credentials(SyncPlatform::GarminConnect);
        if has_garmin_credentials {
            tracing::info!("Found stored Garmin Connect credentials, setting connected state");
            garmin_settings_screen.set_connection_state(GarminConnectionState::Connected);
            // Set enabled config since we have credentials
            garmin_settings_screen.set_config(PlatformConfig {
                enabled: true,
                auto_sync: false, // Default to off until loaded from preferences
            });
        }

        Self {
            current_screen: start_screen,
            theme,
            profile,
            _config: config,
            sensor_manager,
            tokio_runtime,
            _workout_engine: workout_engine,
            _ride_recorder: ride_recorder,
            metrics_calculator,
            audio_engine,
            sensor_setup_screen: SensorSetupScreen::new(),
            ride_screen: RideScreen::new(),
            world_select_screen: WorldSelectScreen::new(),
            avatar_screen: AvatarScreen::new(),
            analytics_screen: AnalyticsScreen::new(),
            settings_screen,
            garmin_settings_screen,
            incline_controller,
            gradient_controller,
            mqtt_client,
            fan_controller,
            mqtt_config,
            streaming_server,
            streaming_config,
            hid_device_manager,
            button_input_handler,
            hid_input_reader,
            executor_event_rx: Some(executor_event_rx),
            sensor_event_rx,
            last_update: Instant::now(),
            sensor_status: "No sensors connected".to_string(),
            connected_sensor_count: 0,
            recovery_state,
            cadence_fusion,
            primary_cadence_sensor: None,
            secondary_cadence_sensor: None,
            focus_manager,
            onboarding_screen,
            // T043: Achievement system initialization
            achievement_tracker: DefaultAchievementTracker::new(user_id),
            achievement_notification_queue: NotificationQueue::default(),
            achievement_notification_widget: AchievementNotificationWidget::default(),
            achievement_checker: AllCheckers::new(),
            cumulative_stats: CumulativeStats::default(),
            user_id,
            database,
            pending_mqtt_test: None,
            pending_fan_test: None,
            // T050: Companion server for mobile app connectivity
            companion_server,

            // T016: OAuth handler for sync platforms
            oauth_handler,
            pending_garmin_oauth: None,
            pending_garmin_disconnect: None,
            // T016/5.5: Credential store and Garmin state tracking
            credential_store,
            pending_garmin_profile: None,
            garmin_pending_uploads: 0,
            garmin_last_sync: None,

            // T018: Voice control engine for hands-free workout control
            #[cfg(feature = "voice-control")]
            voice_engine,
            #[cfg(feature = "voice-control")]
            voice_feedback,
            #[cfg(feature = "voice-control")]
            voice_command_executor,
            #[cfg(feature = "voice-control")]
            voice_event_rx,
            #[cfg(feature = "voice-control")]
            voice_paused_for_audio: false,
        }
    }

    /// Start sensor discovery (BLE and ANT+).
    fn start_sensor_discovery(&mut self) {
        let sensor_manager = self.sensor_manager.clone();
        let rt = self.tokio_runtime.clone();

        rt.spawn(async move {
            let mut sm = sensor_manager.lock().await;
            if let Err(e) = sm.start_discovery().await {
                tracing::error!("Failed to start sensor discovery: {}", e);
            } else {
                tracing::info!("Sensor discovery started");
            }
        });

        self.sensor_setup_screen.set_scanning(true);
    }

    /// Stop sensor discovery.
    fn stop_sensor_discovery(&mut self) {
        let sensor_manager = self.sensor_manager.clone();
        let rt = self.tokio_runtime.clone();

        rt.spawn(async move {
            let mut sm = sensor_manager.lock().await;
            if let Err(e) = sm.stop_discovery().await {
                tracing::error!("Failed to stop sensor discovery: {}", e);
            } else {
                tracing::info!("Sensor discovery stopped");
            }
        });

        self.sensor_setup_screen.set_scanning(false);
    }

    /// Connect to a sensor by device ID.
    #[allow(dead_code)]
    fn connect_to_sensor(&mut self, device_id: String) {
        let sensor_manager = self.sensor_manager.clone();
        let rt = self.tokio_runtime.clone();

        rt.spawn(async move {
            let mut sm = sensor_manager.lock().await;
            if let Err(e) = sm.connect(&device_id).await {
                tracing::error!("Failed to connect to sensor {}: {}", device_id, e);
            } else {
                tracing::info!("Connected to sensor: {}", device_id);
            }
        });
    }

    /// Disconnect from a sensor by device ID.
    #[allow(dead_code)]
    fn disconnect_from_sensor(&mut self, device_id: String) {
        let sensor_manager = self.sensor_manager.clone();
        let rt = self.tokio_runtime.clone();

        rt.spawn(async move {
            let mut sm = sensor_manager.lock().await;
            if let Err(e) = sm.disconnect(&device_id).await {
                tracing::error!("Failed to disconnect from sensor {}: {}", device_id, e);
            } else {
                tracing::info!("Disconnected from sensor: {}", device_id);
            }
        });
    }

    /// Process pending sensor events from the channel.
    fn process_sensor_events(&mut self) {
        // Collect events first to avoid borrow conflict
        let events: Vec<SensorEvent> = if let Some(rx) = &self.sensor_event_rx {
            let mut collected = Vec::new();
            while let Ok(event) = rx.try_recv() {
                collected.push(event);
            }
            collected
        } else {
            return;
        };

        // Now process collected events
        for event in events {
            match event {
                SensorEvent::FailoverActivated {
                    data_type,
                    from_sensor_name,
                    to_sensor_name,
                    ..
                } => {
                    tracing::warn!(
                        "{} sensor failover: {} -> {}",
                        data_type,
                        from_sensor_name,
                        to_sensor_name
                    );
                }
                SensorEvent::Discovered(sensor) => {
                    tracing::debug!("Discovered sensor: {} ({})", sensor.name, sensor.device_id);
                    // Update sensor setup screen with discovered sensors
                    self.sensor_setup_screen.add_discovered_sensor(sensor);
                }
                SensorEvent::ConnectionChanged { device_id, state } => {
                    tracing::info!("Sensor {} connection state: {:?}", device_id, state);
                    match state {
                        ConnectionState::Connected => {
                            self.connected_sensor_count += 1;
                            self.sensor_status = format!(
                                "{} sensor{} connected",
                                self.connected_sensor_count,
                                if self.connected_sensor_count == 1 {
                                    ""
                                } else {
                                    "s"
                                }
                            );
                        }
                        ConnectionState::Disconnected => {
                            if self.connected_sensor_count > 0 {
                                self.connected_sensor_count -= 1;
                            }
                            if self.connected_sensor_count == 0 {
                                self.sensor_status = "No sensors connected".to_string();
                            } else {
                                self.sensor_status = format!(
                                    "{} sensor{} connected",
                                    self.connected_sensor_count,
                                    if self.connected_sensor_count == 1 {
                                        ""
                                    } else {
                                        "s"
                                    }
                                );
                            }
                        }
                        ConnectionState::Connecting => {
                            self.sensor_status = "Connecting...".to_string();
                        }
                        ConnectionState::Reconnecting => {
                            self.sensor_status = "Reconnecting...".to_string();
                        }
                    }
                    self.sensor_setup_screen
                        .update_connection_state(&device_id, state);
                }
                SensorEvent::Data(reading) => {
                    // Only process data if we're on the ride screen and recording
                    if self.current_screen == Screen::Ride && !self.ride_screen.is_paused {
                        // T135: Update cadence fusion with data from this sensor
                        let cadence_f32 = reading.cadence_rpm.map(|c| c as f32);
                        self.update_cadence_fusion(&reading.sensor_id, cadence_f32);

                        // Get fused cadence if available
                        let fused_cadence = self.get_fused_cadence();

                        // Create a modified reading with fused cadence if available
                        let reading_to_process = if fused_cadence.is_some() {
                            let mut modified = reading.clone();
                            modified.cadence_rpm = fused_cadence;
                            modified
                        } else {
                            reading.clone()
                        };

                        // Process the reading through the metrics calculator
                        self.metrics_calculator.process(&reading_to_process);

                        // Update ride screen metrics
                        self.ride_screen.metrics = self.metrics_calculator.get_aggregated();

                        // T071: Update fan controller with current metrics
                        let aggregated = self.metrics_calculator.get_aggregated();
                        let power = aggregated.power_instant.unwrap_or(0);
                        let hr = aggregated.heart_rate;
                        let power_zone = aggregated.power_zone.unwrap_or(1);
                        let hr_zone = aggregated.hr_zone;
                        self.update_fan_controller(power, hr, power_zone, hr_zone);

                        // T080: Broadcast metrics to external displays
                        self.broadcast_streaming_metrics(&aggregated);
                    }
                }
                SensorEvent::ScanStarted => {
                    tracing::debug!("Sensor scan started");
                    self.sensor_setup_screen.set_scanning(true);
                }
                SensorEvent::ScanStopped => {
                    tracing::debug!("Sensor scan stopped");
                    self.sensor_setup_screen.set_scanning(false);
                }
                SensorEvent::Error(err) => {
                    tracing::error!("Sensor error: {}", err);
                    self.sensor_status = format!("Error: {}", err);
                }
            }
        }
    }

    /// Update elapsed time on ride screen.
    fn update_ride_time(&mut self) {
        if self.current_screen == Screen::Ride
            && !self.ride_screen.is_paused
            && self.ride_screen.recording_status
                == rustride::recording::types::RecordingStatus::Recording
        {
            let now = Instant::now();
            let elapsed = now.duration_since(self.last_update);
            if elapsed.as_secs() >= 1 {
                self.ride_screen.elapsed_seconds += 1;
                self.last_update = now;
            }
        }
    }

    /// Update fan controller with current metrics (T071).
    ///
    /// Sends power and HR zone data to the fan controller for zone-based speed adjustment.
    fn update_fan_controller(
        &self,
        power: u16,
        hr: Option<u8>,
        power_zone: u8,
        hr_zone: Option<u8>,
    ) {
        if self.mqtt_config.enabled {
            self.fan_controller
                .update_metrics(power, hr, power_zone, hr_zone);
        }
    }

    /// Start MQTT connection and fan controller when a ride begins (T071/4.1).
    ///
    /// If MQTT is enabled in the configuration, this method:
    /// 1. Connects to the MQTT broker asynchronously
    /// 2. Starts the fan controller for zone-based fan speed control
    ///
    /// This should be called when a ride starts (free ride or workout).
    fn start_mqtt_fan_control(&self) {
        if !self.mqtt_config.enabled {
            tracing::debug!("MQTT not enabled, skipping fan control initialization");
            return;
        }

        let mqtt_client = self.mqtt_client.clone();
        let fan_controller = self.fan_controller.clone();
        let mqtt_config = self.mqtt_config.clone();

        self.tokio_runtime.spawn(async move {
            // Connect to MQTT broker
            tracing::info!("Starting MQTT connection for fan control");
            match mqtt_client.connect(&mqtt_config).await {
                Ok(()) => {
                    tracing::info!("MQTT connection initiated successfully");

                    // Start the fan controller
                    if let Err(e) = fan_controller.start().await {
                        tracing::error!("Failed to start fan controller: {}", e);
                    } else {
                        tracing::info!("Fan controller started");
                    }
                }
                Err(e) => {
                    tracing::error!("Failed to connect to MQTT broker: {}", e);
                }
            }
        });
    }

    /// Stop MQTT connection and fan controller when a ride ends (T071/4.2).
    ///
    /// If MQTT is enabled in the configuration, this method:
    /// 1. Stops the fan controller (turns off all fans)
    /// 2. Disconnects from the MQTT broker
    ///
    /// This should be called when a ride ends (completion, cancel, or navigation away).
    fn stop_mqtt_fan_control(&self) {
        if !self.mqtt_config.enabled {
            tracing::debug!("MQTT not enabled, skipping fan control shutdown");
            return;
        }

        let mqtt_client = self.mqtt_client.clone();
        let fan_controller = self.fan_controller.clone();

        self.tokio_runtime.spawn(async move {
            // Stop the fan controller (turns off all fans)
            tracing::info!("Stopping fan controller");
            if let Err(e) = fan_controller.stop().await {
                tracing::error!("Failed to stop fan controller: {}", e);
            } else {
                tracing::info!("Fan controller stopped, fans turned off");
            }

            // Disconnect from MQTT broker
            tracing::info!("Disconnecting from MQTT broker");
            if let Err(e) = mqtt_client.disconnect().await {
                tracing::error!("Failed to disconnect from MQTT broker: {}", e);
            } else {
                tracing::info!("MQTT broker disconnected");
            }
        });
    }

    /// Update MQTT connection status on ride screen (T071/4.4).
    ///
    /// Gets the current connection state from the MQTT client and updates
    /// the ride screen so it can display the fan control status.
    fn update_mqtt_status_on_ride_screen(&mut self) {
        let connection_state = self.mqtt_client.connection_state();
        self.ride_screen
            .update_mqtt_state(connection_state, self.mqtt_config.enabled);
    }

    /// Update fan states on ride screen (T012/6.2).
    ///
    /// Gets the current fan states from the fan controller and updates
    /// the ride screen so it can display fan speed and mode status.
    fn update_fan_states_on_ride_screen(&mut self) {
        if self.mqtt_config.enabled {
            let fan_states = self.fan_controller.get_states();
            self.ride_screen.update_fan_states(fan_states);
        }
    }

    /// Process fan control action from ride screen (T012/6.2).
    ///
    /// Handles user interactions with the fan control panel:
    /// - SetSpeed: Sets manual fan speed and disables auto mode
    /// - SetAutoMode: Toggles between automatic zone-based and manual control
    fn process_fan_control_action(&mut self, action: FanControlAction) {
        match action {
            FanControlAction::SetSpeed { fan_id, speed } => {
                tracing::info!("Setting fan {} speed to {}%", fan_id, speed);
                let fan_controller = self.fan_controller.clone();
                self.tokio_runtime.spawn(async move {
                    if let Err(e) = fan_controller.set_speed(&fan_id, speed).await {
                        tracing::error!("Failed to set fan speed: {}", e);
                    }
                });
            }
            FanControlAction::SetAutoMode { fan_id, enabled } => {
                tracing::info!(
                    "Setting fan {} auto mode to {}",
                    fan_id,
                    if enabled { "AUTO" } else { "MANUAL" }
                );
                self.fan_controller.set_auto_mode(&fan_id, enabled);
            }
        }
    }

    /// Update streaming server with current metrics (T080).
    ///
    /// Broadcasts metrics to all connected external displays.
    fn broadcast_streaming_metrics(
        &self,
        aggregated: &rustride::metrics::calculator::AggregatedMetrics,
    ) {
        if self.streaming_config.enabled && self.streaming_server.is_running() {
            let metrics = StreamingMetrics {
                timestamp_ms: aggregated.elapsed_time.as_millis() as u64,
                power: aggregated.power_instant,
                heart_rate: aggregated.heart_rate,
                cadence: aggregated.cadence,
                speed: aggregated.speed,
                distance: Some(aggregated.distance as f32),
                elapsed_time: aggregated.elapsed_time,
                current_interval: None, // TODO: Get from workout engine
                zone_name: aggregated.power_zone.map(|z| format!("Zone {}", z)),
                gradient: None, // TODO: Get from gradient controller
                left_right_balance: None,
                calories: Some(aggregated.calories),
                normalized_power: aggregated.normalized_power,
                intensity_factor: aggregated.intensity_factor,
            };
            self.streaming_server.broadcast_metrics(&metrics);
        }
    }

    /// Update cadence fusion with a new reading from a sensor (T135).
    ///
    /// Automatically assigns sensors to primary/secondary roles based on
    /// connection order. First cadence-capable sensor becomes primary.
    fn update_cadence_fusion(&mut self, sensor_id: &uuid::Uuid, cadence: Option<f32>) {
        // Skip if no cadence data
        if cadence.is_none() {
            return;
        }

        // Assign sensor roles if not yet assigned
        if self.primary_cadence_sensor.is_none() {
            self.primary_cadence_sensor = Some(*sensor_id);
            tracing::info!("Assigned primary cadence sensor: {}", sensor_id);
        } else if self.secondary_cadence_sensor.is_none()
            && self.primary_cadence_sensor != Some(*sensor_id)
        {
            self.secondary_cadence_sensor = Some(*sensor_id);
            tracing::info!("Assigned secondary cadence sensor: {}", sensor_id);
        }

        // Feed data to fusion based on sensor role
        if self.primary_cadence_sensor == Some(*sensor_id) {
            self.cadence_fusion.update(cadence, None);
        } else if self.secondary_cadence_sensor == Some(*sensor_id) {
            // Get current primary value to pass along
            let diag = self.cadence_fusion.get_diagnostics();
            self.cadence_fusion.update(diag.primary_value, cadence);
        }
    }

    /// Get the fused cadence value if available (T135).
    ///
    /// Returns the fused cadence only when both sensors are active.
    /// Falls back to single sensor if fusion is not in dual-sensor mode.
    fn get_fused_cadence(&self) -> Option<u8> {
        let diag = self.cadence_fusion.get_diagnostics();

        // Only use fused value when we have meaningful fusion data
        match diag.mode {
            FusionMode::DualSensor | FusionMode::Inconsistent => {
                diag.fused_value.map(|v| v.round() as u8)
            }
            FusionMode::PrimaryOnly | FusionMode::SecondaryOnly => {
                // In fallback mode, still use the fused/smoothed value
                diag.fused_value.map(|v| v.round() as u8)
            }
            FusionMode::NoData => None,
        }
    }

    /// Get cadence fusion diagnostics for display (T135).
    #[allow(dead_code)]
    pub fn get_cadence_fusion_diagnostics(&self) -> rustride::sensors::FusionDiagnostics {
        self.cadence_fusion.get_diagnostics()
    }

    /// Reset cadence fusion state (T135).
    ///
    /// Called when ending a ride to clear sensor assignments.
    fn reset_cadence_fusion(&mut self) {
        self.cadence_fusion.reset();
        self.primary_cadence_sensor = None;
        self.secondary_cadence_sensor = None;
        tracing::debug!("Cadence fusion state reset");
    }

    /// T091: Poll for learned button from HID input handler.
    ///
    /// Called each frame to check if a button was learned and update the settings screen.
    fn poll_learned_button(&mut self) {
        // Only poll when in learning mode and on the Settings screen
        if self.current_screen != Screen::Settings {
            return;
        }

        // Check if the button input handler has a learned button
        if self.button_input_handler.is_learning() {
            if let Some(button_code) = self.button_input_handler.get_learned_button() {
                tracing::info!("Learned button code: {}", button_code);
                // Pass the learned button code to the settings screen
                self.settings_screen.set_learned_button(button_code);
                // Stop learning mode in the handler (button was captured)
                self.button_input_handler.stop_learning_mode();
            }
        }
    }

    /// T071/4.3: Poll for MQTT connection test result.
    ///
    /// Called each frame to check if a pending MQTT test has completed.
    fn poll_mqtt_test(&mut self) {
        // Only poll when on the Settings screen
        if self.current_screen != Screen::Settings {
            return;
        }

        // Check if we have a pending test
        if let Some(handle) = &mut self.pending_mqtt_test {
            // Check if the task has completed (non-blocking)
            if handle.is_finished() {
                // Take ownership of the handle
                if let Some(handle) = self.pending_mqtt_test.take() {
                    // Block on the result (it's already finished, so this is instant)
                    match self.tokio_runtime.block_on(handle) {
                        Ok(result) => {
                            tracing::info!(
                                "MQTT test completed: success={}, message={}",
                                result.success,
                                result.message
                            );
                            self.settings_screen
                                .set_mqtt_test_result(result.success, result.message);
                        }
                        Err(e) => {
                            tracing::error!("MQTT test task panicked: {}", e);
                            self.settings_screen
                                .set_mqtt_test_result(false, format!("Internal error: {}", e));
                        }
                    }
                }
            }
        }
    }

    /// T012/6.3: Poll for fan test result.
    ///
    /// Called each frame to check if a pending fan test has completed.
    fn poll_fan_test(&mut self) {
        // Only poll when on the Settings screen
        if self.current_screen != Screen::Settings {
            return;
        }

        // Check if we have a pending test
        if let Some(handle) = &mut self.pending_fan_test {
            // Check if the task has completed (non-blocking)
            if handle.is_finished() {
                // Take ownership of the handle
                if let Some(handle) = self.pending_fan_test.take() {
                    // Block on the result (it's already finished, so this is instant)
                    match self.tokio_runtime.block_on(handle) {
                        Ok(result) => {
                            tracing::info!(
                                "Fan test completed: success={}, message={}",
                                result.success,
                                result.message
                            );
                            self.settings_screen
                                .set_fan_test_result(result.success, result.message);
                        }
                        Err(e) => {
                            tracing::error!("Fan test task panicked: {}", e);
                            self.settings_screen
                                .set_fan_test_result(false, format!("Internal error: {}", e));
                        }
                    }
                }
            }
        }
    }

    /// T016/5.2: Poll for Garmin OAuth result.
    ///
    /// Called each frame to check if a pending OAuth authorization has completed.
    /// Also detects when OAuth callback completes by checking for stored credentials.
    fn poll_garmin_oauth(&mut self) {
        // Only poll when on the Garmin Settings screen
        if self.current_screen != Screen::GarminSettings {
            return;
        }

        // Check if we have a pending OAuth task (browser opening)
        if let Some(handle) = &mut self.pending_garmin_oauth {
            // Check if the task has completed (non-blocking)
            if handle.is_finished() {
                // Take ownership of the handle
                if let Some(handle) = self.pending_garmin_oauth.take() {
                    // Block on the result (it's already finished, so this is instant)
                    match self.tokio_runtime.block_on(handle) {
                        Ok(Ok(_url)) => {
                            // OAuth flow started successfully, browser opened
                            // Stay in Connecting state - callback will complete the flow
                            tracing::info!(
                                "Garmin OAuth browser opened, waiting for user authorization"
                            );
                        }
                        Ok(Err(error_msg)) => {
                            // OAuth flow failed
                            tracing::error!("Garmin OAuth failed: {}", error_msg);
                            self.garmin_settings_screen
                                .set_connection_state(GarminConnectionState::Error(error_msg));
                        }
                        Err(e) => {
                            // Task panicked
                            tracing::error!("Garmin OAuth task panicked: {}", e);
                            self.garmin_settings_screen.set_connection_state(
                                GarminConnectionState::Error(format!("Internal error: {}", e)),
                            );
                        }
                    }
                }
            }
        }

        // T016/5.5: Check if OAuth callback has completed (credentials stored)
        // This detects when the user completes authorization in the browser
        if matches!(
            self.garmin_settings_screen.connection_state,
            GarminConnectionState::Connecting
        ) {
            // Check if credentials appeared (OAuth callback stored them)
            if self
                .credential_store
                .has_credentials(SyncPlatform::GarminConnect)
            {
                tracing::info!("Garmin OAuth callback completed, credentials stored");

                // Set connected state
                self.garmin_settings_screen
                    .set_connection_state(GarminConnectionState::Connected);
                self.garmin_settings_screen.set_config(PlatformConfig {
                    enabled: true,
                    auto_sync: false, // User can enable this later
                });

                // Start fetching user profile
                self.start_garmin_profile_fetch();
            }
        }
    }

    /// T016/5.3: Poll for Garmin disconnect result.
    ///
    /// Called each frame to check if a pending disconnect operation has completed.
    fn poll_garmin_disconnect(&mut self) {
        // Only poll when on the Garmin Settings screen
        if self.current_screen != Screen::GarminSettings {
            return;
        }

        // Check if we have a pending disconnect task
        if let Some(handle) = &mut self.pending_garmin_disconnect {
            // Check if the task has completed (non-blocking)
            if handle.is_finished() {
                // Take ownership of the handle
                if let Some(handle) = self.pending_garmin_disconnect.take() {
                    // Block on the result (it's already finished, so this is instant)
                    match self.tokio_runtime.block_on(handle) {
                        Ok(Ok(())) => {
                            // Disconnect successful
                            tracing::info!("Garmin Connect disconnected successfully");
                            self.garmin_settings_screen
                                .set_connection_state(GarminConnectionState::Disconnected);
                            // Clear the user profile and sync state
                            self.garmin_settings_screen.set_user_profile(None);
                            self.garmin_settings_screen.set_pending_uploads(0);
                            self.garmin_settings_screen.set_last_sync(None);
                            // Clear in-memory sync state
                            self.garmin_pending_uploads = 0;
                            self.garmin_last_sync = None;
                        }
                        Ok(Err(error_msg)) => {
                            // Disconnect failed
                            tracing::error!("Garmin disconnect failed: {}", error_msg);
                            self.garmin_settings_screen
                                .set_connection_state(GarminConnectionState::Error(error_msg));
                        }
                        Err(e) => {
                            // Task panicked
                            tracing::error!("Garmin disconnect task panicked: {}", e);
                            self.garmin_settings_screen.set_connection_state(
                                GarminConnectionState::Error(format!("Internal error: {}", e)),
                            );
                        }
                    }
                }
            }
        }
    }

    /// T016/5.5: Poll for Garmin profile fetch result.
    ///
    /// Called each frame to check if a pending profile fetch has completed.
    fn poll_garmin_profile(&mut self) {
        // Only poll when on the Garmin Settings screen
        if self.current_screen != Screen::GarminSettings {
            return;
        }

        // Check if we have a pending profile fetch task
        if let Some(handle) = &mut self.pending_garmin_profile {
            // Check if the task has completed (non-blocking)
            if handle.is_finished() {
                // Take ownership of the handle
                if let Some(handle) = self.pending_garmin_profile.take() {
                    // Block on the result (it's already finished, so this is instant)
                    match self.tokio_runtime.block_on(handle) {
                        Ok(Ok(profile)) => {
                            tracing::info!(
                                "Garmin profile fetched: {} ({})",
                                profile.readable_name(),
                                profile.display_name
                            );
                            self.garmin_settings_screen.set_user_profile(Some(profile));
                        }
                        Ok(Err(error_msg)) => {
                            tracing::warn!("Failed to fetch Garmin profile: {}", error_msg);
                            // Don't change connection state - profile fetch is not critical
                            // User can still see connected state without profile details
                        }
                        Err(e) => {
                            tracing::error!("Garmin profile fetch task panicked: {}", e);
                        }
                    }
                }
            }
        }
    }

    /// T016/5.5: Start fetching the Garmin user profile asynchronously.
    ///
    /// This creates a GarminClient, loads credentials, and fetches the user profile.
    fn start_garmin_profile_fetch(&mut self) {
        // Don't start a new fetch if one is already in progress
        if self.pending_garmin_profile.is_some() {
            return;
        }

        let credential_store = self.credential_store.clone();
        let handle = self.tokio_runtime.spawn(async move {
            // Get stored tokens
            let tokens = credential_store
                .get_tokens(SyncPlatform::GarminConnect)
                .await
                .map_err(|e| format!("Failed to get credentials: {}", e))?
                .ok_or_else(|| "No credentials found".to_string())?;

            // Create a GarminClient with the access token
            let client = GarminClient::new();
            client.set_access_token(tokens.access_token).await;

            // Fetch the user profile
            client
                .get_user_profile()
                .await
                .map_err(|e| format!("API error: {}", e))
        });

        self.pending_garmin_profile = Some(handle);
    }

    /// T016/5.5: Refresh Garmin settings screen state from stored credentials.
    ///
    /// Called when navigating to the Garmin settings screen to ensure
    /// connection status, profile, and pending uploads are up to date.
    fn refresh_garmin_settings_state(&mut self) {
        // Check if we have stored credentials
        let has_credentials = self
            .credential_store
            .has_credentials(SyncPlatform::GarminConnect);

        if has_credentials {
            // Update connection state if not already connected
            if !self.garmin_settings_screen.is_connected() {
                self.garmin_settings_screen
                    .set_connection_state(GarminConnectionState::Connected);
                self.garmin_settings_screen.set_config(PlatformConfig {
                    enabled: true,
                    auto_sync: self.garmin_settings_screen.config.auto_sync,
                });
            }

            // Start profile fetch if we don't have a profile yet
            if self.garmin_settings_screen.user_profile.is_none()
                && self.pending_garmin_profile.is_none()
            {
                self.start_garmin_profile_fetch();
            }

            // Update pending uploads count (from in-memory cache for now)
            self.garmin_settings_screen
                .set_pending_uploads(self.garmin_pending_uploads);

            // Update last sync timestamp (from in-memory cache for now)
            // This will be populated when actual syncs complete
            self.garmin_settings_screen
                .set_last_sync(self.garmin_last_sync.clone());
        } else {
            // No credentials - ensure disconnected state
            if self.garmin_settings_screen.is_connected() {
                self.garmin_settings_screen
                    .set_connection_state(GarminConnectionState::Disconnected);
                self.garmin_settings_screen.set_user_profile(None);
                self.garmin_settings_screen
                    .set_config(PlatformConfig::default());
                self.garmin_settings_screen.set_pending_uploads(0);
                self.garmin_settings_screen.set_last_sync(None);
            }
        }
    }

    /// T091: Process pending executor events for UI navigation.
    ///
    /// Called each frame to handle navigation and fullscreen events from HID button actions.
    fn process_executor_events(&mut self) {
        let Some(rx) = &mut self.executor_event_rx else {
            return;
        };

        // Process all pending events
        while let Ok(event) = rx.try_recv() {
            match event {
                ExecutorEvent::NavigationRequest(target) => {
                    // Only handle navigation when on the Ride screen
                    if self.current_screen == Screen::Ride {
                        match target {
                            NavigationTarget::Metrics => {
                                tracing::info!("HID action: switching to metrics view");
                                self.ride_screen.set_view(RideView::Metrics);
                            }
                            NavigationTarget::Map => {
                                tracing::info!("HID action: switching to map view");
                                self.ride_screen.set_view(RideView::Map);
                            }
                            NavigationTarget::Workout => {
                                tracing::info!("HID action: switching to workout view");
                                self.ride_screen.show_workout_view();
                            }
                        }
                    }
                }
                ExecutorEvent::FullscreenToggle => {
                    // Handle fullscreen toggle when on the Ride screen
                    if self.current_screen == Screen::Ride {
                        tracing::info!("HID action: toggling fullscreen mode");
                        self.ride_screen.toggle_fullscreen();
                    }
                }
                ExecutorEvent::ActionExecuted(result) => {
                    // Log action results for debugging
                    tracing::debug!(
                        "Action executed: {:?}, success: {}",
                        result.action,
                        result.success
                    );
                }
                ExecutorEvent::LapMarked(lap) => {
                    tracing::info!("Lap {} marked at {}s", lap.lap_number, lap.elapsed_seconds);
                }
                ExecutorEvent::CustomAction { command } => {
                    tracing::info!("Custom action: {}", command);
                }
            }
        }
    }

    /// T043: Check achievements after ride completion.
    ///
    /// This analyzes the completed ride metrics and cumulative stats
    /// to determine which achievements have been earned.
    fn check_ride_achievements(&mut self) {
        // Build ride metrics from the completed ride
        let ride_id = Uuid::new_v4();
        let metrics = self.ride_screen.metrics.clone();

        let ride_metrics = RideMetrics {
            ride_id,
            distance_km: metrics.distance / 1000.0, // Convert m to km
            duration_secs: self.ride_screen.elapsed_seconds,
            elevation_gain_m: 0.0, // Would come from gradient controller if available
            avg_power: self.metrics_calculator.average_power(),
            normalized_power: metrics.normalized_power,
            max_power: self.metrics_calculator.max_power(),
            avg_hr: metrics.heart_rate,
            max_hr: metrics.heart_rate, // Use current HR as max (simplified)
            avg_cadence: metrics.cadence,
            calories: Some(metrics.calories),
            workout_completed: self.ride_screen.workout.is_some()
                && self.ride_screen.workout_status
                    == rustride::workouts::types::WorkoutStatus::Completed,
            workout_id: self.ride_screen.workout.as_ref().map(|_| Uuid::new_v4()),
            tss: metrics.tss,
            intensity_factor: metrics.intensity_factor,
            ..Default::default()
        };

        // Update cumulative stats
        self.cumulative_stats.total_distance_km += ride_metrics.distance_km;
        self.cumulative_stats.total_time_secs += ride_metrics.duration_secs as u64;
        self.cumulative_stats.total_rides += 1;
        if ride_metrics.workout_completed {
            self.cumulative_stats.total_workouts += 1;
        }

        // Check for earned achievements
        let earned = self
            .achievement_checker
            .check_all(&ride_metrics, &self.cumulative_stats);

        // Award achievements and queue notifications
        for achievement in earned {
            if let Some(earned_achievement) =
                self.achievement_tracker.award(&achievement, Some(ride_id))
            {
                tracing::info!(
                    "Achievement unlocked: {} (+{} XP)",
                    achievement.name,
                    earned_achievement.xp_awarded
                );

                // Queue notification
                let notification = rustride::achievements::AchievementNotification::new(
                    self.user_id,
                    achievement.title.clone(),
                    &achievement.description,
                    achievement.category,
                    achievement.tier,
                    earned_achievement.xp_awarded,
                );
                self.achievement_notification_queue.push(notification);
            }
        }
    }

    /// Update incline controller with route gradient (T043).
    ///
    /// This is called during World3D rides to send gradient commands to the trainer.
    fn update_incline_from_gradient(&mut self, gradient_percent: f32, delta_time: f32) {
        if !self.incline_controller.is_enabled() {
            return;
        }

        // Update the incline controller with the route gradient
        self.incline_controller.set_gradient(gradient_percent);

        // Update gradient smoothing
        self.incline_controller.update_smoothing();

        // Use the gradient controller for rate-limiting and FTMS command generation
        if let Some(smoothed_gradient) = self.gradient_controller.update(
            self.incline_controller.get_state().smoothed_gradient,
            delta_time,
        ) {
            // Build and send FTMS command (in a real implementation)
            let _ftms_command = self.gradient_controller.build_ftms_command();
            tracing::debug!(
                "Sending gradient to trainer: {:.1}% (raw: {:.1}%)",
                smoothed_gradient,
                gradient_percent
            );
        }
    }

    /// T018: Pause voice recognition during audio playback to prevent feedback loops.
    ///
    /// This should be called before starting TTS or playing any audio cues.
    #[cfg(feature = "voice-control")]
    fn pause_voice_for_audio(&mut self) {
        if self.voice_paused_for_audio {
            return; // Already paused
        }

        if let Some(ref engine) = self.voice_engine {
            if engine.is_listening() {
                if let Err(e) = engine.pause() {
                    tracing::warn!("Failed to pause voice engine for audio: {}", e);
                } else {
                    self.voice_paused_for_audio = true;
                    tracing::debug!("Voice recognition paused for audio playback");
                }
            }
        }
    }

    /// T018: Resume voice recognition after audio playback completes.
    ///
    /// This should be called after TTS or audio cues finish playing.
    #[cfg(feature = "voice-control")]
    fn resume_voice_after_audio(&mut self) {
        if !self.voice_paused_for_audio {
            return; // Not paused
        }

        if let Some(ref engine) = self.voice_engine {
            if engine.state() == VoiceEngineState::Paused {
                if let Err(e) = engine.resume() {
                    tracing::warn!("Failed to resume voice engine after audio: {}", e);
                } else {
                    self.voice_paused_for_audio = false;
                    tracing::debug!("Voice recognition resumed after audio playback");
                }
            }
        }
    }

    /// T018: Process voice engine events and execute recognized commands.
    ///
    /// Called each frame to handle voice control events and dispatch actions.
    #[cfg(feature = "voice-control")]
    fn process_voice_events(&mut self) {
        // Take the receiver temporarily to avoid borrow issues
        let Some(mut rx) = self.voice_event_rx.take() else {
            return;
        };

        // Build executor context based on current app state
        let is_ride_active = self.current_screen == Screen::Ride;
        let is_workout_active = is_ride_active && self.ride_screen.workout.is_some();
        let is_ride_paused = is_ride_active && self.ride_screen.is_paused;

        let context = ExecutorContext::new()
            .with_ride_active(is_ride_active)
            .with_workout_active(is_workout_active)
            .with_ride_paused(is_ride_paused);

        // Process all pending events
        loop {
            match rx.try_recv() {
                Ok(event) => {
                    self.handle_voice_event(event, &context);
                }
                Err(tokio::sync::broadcast::error::TryRecvError::Empty) => {
                    break;
                }
                Err(tokio::sync::broadcast::error::TryRecvError::Lagged(count)) => {
                    tracing::warn!("Voice event receiver lagged by {} events", count);
                    // Continue processing from current position
                }
                Err(tokio::sync::broadcast::error::TryRecvError::Closed) => {
                    tracing::debug!("Voice event channel closed");
                    // Don't put the receiver back if channel is closed
                    return;
                }
            }
        }

        // Put the receiver back
        self.voice_event_rx = Some(rx);
    }

    /// T018: Handle a single voice engine event.
    #[cfg(feature = "voice-control")]
    fn handle_voice_event(&mut self, event: VoiceEngineEvent, context: &ExecutorContext) {
        match event {
            VoiceEngineEvent::CommandRecognized {
                command,
                text,
                confidence,
            } => {
                tracing::info!(
                    "Voice command recognized: {:?} ('{}', confidence: {:?})",
                    command,
                    text,
                    confidence
                );

                // Check if command is valid in current context
                let mapping = self
                    .voice_command_executor
                    .map_with_context(&command, context);

                if mapping.valid {
                    // Play feedback tone
                    if self.voice_feedback.is_some() {
                        // Pause recognition during feedback
                        self.pause_voice_for_audio();
                        if let Some(ref feedback) = self.voice_feedback {
                            if let Err(e) = feedback.play(VoiceFeedbackEvent::CommandRecognized) {
                                tracing::debug!("Voice feedback failed: {}", e);
                            }
                        }
                        // Resume after a short delay (feedback will be async)
                        // In practice, we'd wait for TTS to complete
                    }

                    // Execute the action
                    if let Some(action) = mapping.action {
                        self.execute_voice_action(action);
                    }

                    // Resume voice recognition
                    self.resume_voice_after_audio();
                } else {
                    tracing::debug!(
                        "Voice command {:?} not valid in current context: {:?}",
                        command,
                        mapping.reason
                    );

                    // Play error feedback
                    if let Some(ref feedback) = self.voice_feedback {
                        if let Err(e) = feedback.play(VoiceFeedbackEvent::CommandFailed) {
                            tracing::debug!("Voice feedback failed: {}", e);
                        }
                    }
                }
            }
            VoiceEngineEvent::WakeWordDetected {
                phrase,
                duration_ms,
            } => {
                tracing::info!(
                    "Wake word detected: '{}' (listening for {}ms)",
                    phrase,
                    duration_ms
                );

                if self.voice_feedback.is_some() {
                    self.pause_voice_for_audio();
                    if let Some(ref feedback) = self.voice_feedback {
                        if let Err(e) = feedback.play(VoiceFeedbackEvent::WakeWordDetected) {
                            tracing::debug!("Voice feedback failed: {}", e);
                        }
                    }
                    self.resume_voice_after_audio();
                }
            }
            VoiceEngineEvent::WakeWordTimeout => {
                tracing::debug!("Wake word listening period timed out");

                if let Some(ref feedback) = self.voice_feedback {
                    if let Err(e) = feedback.play(VoiceFeedbackEvent::ListeningEnded) {
                        tracing::debug!("Voice feedback failed: {}", e);
                    }
                }
            }
            VoiceEngineEvent::CommandCooldown {
                command,
                remaining_ms,
            } => {
                tracing::debug!(
                    "Voice command {:?} blocked by cooldown ({}ms remaining)",
                    command,
                    remaining_ms
                );

                if let Some(ref feedback) = self.voice_feedback {
                    if let Err(e) = feedback.play(VoiceFeedbackEvent::CooldownBlocked) {
                        tracing::debug!("Voice feedback failed: {}", e);
                    }
                }
            }
            VoiceEngineEvent::StateChanged { from, to } => {
                tracing::debug!("Voice engine state changed: {} -> {}", from, to);
            }
            VoiceEngineEvent::Error { message } => {
                tracing::error!("Voice engine error: {}", message);
            }
            VoiceEngineEvent::PartialResult { text } => {
                tracing::trace!("Partial recognition: {}", text);
            }
            VoiceEngineEvent::FinalResult { text, confidence } => {
                tracing::debug!(
                    "Final result (no command matched): '{}' ({:?})",
                    text,
                    confidence
                );
            }
            _ => {
                // Handle other events as needed
            }
        }
    }

    /// T018: Execute a voice command action.
    #[cfg(feature = "voice-control")]
    fn execute_voice_action(&mut self, action: rustride::hid::ButtonAction) {
        use rustride::hid::ButtonAction;

        match action {
            ButtonAction::PauseResume => {
                if self.current_screen == Screen::Ride {
                    self.ride_screen.is_paused = !self.ride_screen.is_paused;
                    tracing::info!(
                        "Voice command: {}",
                        if self.ride_screen.is_paused {
                            "Paused"
                        } else {
                            "Resumed"
                        }
                    );
                }
            }
            ButtonAction::SkipInterval => {
                if self.current_screen == Screen::Ride && self.ride_screen.workout.is_some() {
                    // Skip to next interval in workout
                    tracing::info!("Voice command: Skip interval");
                    // Workout skip would be implemented via workout engine
                }
            }
            ButtonAction::AddLapMarker => {
                if self.current_screen == Screen::Ride {
                    // Add lap marker
                    tracing::info!("Voice command: Lap marked");
                    // Lap marking would be implemented via ride recorder
                }
            }
            ButtonAction::EndRide => {
                if self.current_screen == Screen::Ride {
                    // End workout/ride
                    tracing::info!("Voice command: End workout");
                    // This would trigger the ride end flow
                }
            }
            _ => {
                tracing::debug!("Voice action {:?} not yet implemented", action);
            }
        }
    }

    /// Navigate to a different screen.
    fn navigate(&mut self, screen: Screen) {
        tracing::debug!("Navigating from {:?} to {:?}", self.current_screen, screen);

        // Populate available voices when entering Settings screen
        if matches!(screen, Screen::Settings) {
            let voices = self.audio_engine.tts_provider().get_voices();
            self.settings_screen.set_available_voices(voices);
        }

        self.current_screen = screen;
    }

    /// Toggle the theme between dark and light.
    fn toggle_theme(&mut self, ctx: &egui::Context) {
        self.theme = match self.theme {
            Theme::Dark => Theme::Light,
            Theme::Light => Theme::Dark,
        };
        ctx.set_visuals(self.theme.visuals());
    }

    /// Render the crash recovery dialog.
    fn render_recovery_dialog(&mut self, ctx: &egui::Context) {
        if let RecoveryState::Pending {
            timestamp,
            duration,
            sample_count,
        } = &self.recovery_state
        {
            let timestamp = timestamp.clone();
            let duration = duration.clone();
            let sample_count = *sample_count;

            egui::Window::new("Recover Previous Ride?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(400.0);

                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("⚠")
                                    .size(24.0)
                                    .color(egui::Color32::from_rgb(251, 188, 4)),
                            );
                            ui.label(
                                egui::RichText::new("Unsaved Ride Detected")
                                    .size(18.0)
                                    .strong(),
                            );
                        });

                        ui.add_space(12.0);

                        ui.label(
                            "It looks like RustRide closed unexpectedly during your last ride.",
                        );
                        ui.label("Would you like to recover your ride data?");

                        ui.add_space(12.0);

                        // Recovery data details
                        ui.group(|ui| {
                            ui.set_min_width(ui.available_width() - 8.0);

                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Started:").strong());
                                ui.label(&timestamp);
                            });

                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Duration:").strong());
                                ui.label(&duration);
                            });

                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Data points:").strong());
                                ui.label(format!("{}", sample_count));
                            });
                        });

                        ui.add_space(16.0);

                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new("Discard")
                                        .fill(egui::Color32::from_rgb(160, 160, 170)),
                                )
                                .clicked()
                            {
                                tracing::info!("User discarded crash recovery data");
                                // TODO: Actually discard the recovery data
                                self.recovery_state = RecoveryState::None;
                            }

                            ui.add_space(16.0);

                            if ui
                                .add(
                                    egui::Button::new("Recover Ride")
                                        .fill(egui::Color32::from_rgb(52, 168, 83)),
                                )
                                .clicked()
                            {
                                tracing::info!("User chose to recover crash data");
                                // TODO: Actually recover the data and show ride summary
                                self.recovery_state = RecoveryState::None;
                                // Navigate to ride summary with recovered data
                                self.current_screen = Screen::RideSummary;
                            }
                        });
                    });
                });
        }
    }
}

impl eframe::App for RustRideApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Process sensor events each frame
        self.process_sensor_events();

        // T091: Process HID executor events for UI navigation
        self.process_executor_events();

        // T091: Poll for learned buttons from HID input handler
        self.poll_learned_button();

        // T071/4.3: Poll for MQTT connection test result
        self.poll_mqtt_test();

        // T012/6.3: Poll for fan test result
        self.poll_fan_test();

        // T016/5.2: Poll for Garmin OAuth result
        self.poll_garmin_oauth();

        // T016/5.3: Poll for Garmin disconnect result
        self.poll_garmin_disconnect();

        // T016/5.5: Poll for Garmin profile fetch result
        self.poll_garmin_profile();

        // T018: Process voice engine events for voice control
        #[cfg(feature = "voice-control")]
        self.process_voice_events();

        // Update ride time if recording
        self.update_ride_time();

        // Request repaint to keep UI responsive (for sensor updates, HID learning mode, MQTT test, fan test, OAuth, disconnect, profile fetch, voice control)
        #[cfg(feature = "voice-control")]
        let voice_active = self.voice_engine.is_some();
        #[cfg(not(feature = "voice-control"))]
        let voice_active = false;

        if self.current_screen == Screen::Ride
            || self.current_screen == Screen::SensorSetup
            || voice_active
            || (self.current_screen == Screen::Settings
                && (self.button_input_handler.is_learning()
                    || self.pending_mqtt_test.is_some()
                    || self.pending_fan_test.is_some()))
            || (self.current_screen == Screen::GarminSettings
                && (self.pending_garmin_oauth.is_some()
                    || self.pending_garmin_disconnect.is_some()
                    || self.pending_garmin_profile.is_some()))
        {
            ctx.request_repaint();
        }

        // T029: Clear focus manager widgets at start of each frame
        self.focus_manager.clear_widgets();

        // T029: Handle focus navigation (Tab/Shift+Tab)
        self.focus_manager.handle_keyboard_input(ctx);

        // Handle keyboard shortcuts
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.current_screen != Screen::Home {
            self.navigate(Screen::Home);
        }

        // Top panel with navigation
        egui::TopBottomPanel::top("top_panel").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("RustRide");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Theme toggle
                    let theme_icon = match self.theme {
                        Theme::Dark => "🌙",
                        Theme::Light => "☀",
                    };
                    if ui.button(theme_icon).clicked() {
                        self.toggle_theme(ctx);
                    }

                    // Profile
                    ui.label(&self.profile.name);
                    ui.label(format!("FTP: {}W", self.profile.ftp));
                });
            });
        });

        // Main content area
        egui::CentralPanel::default().show(ctx, |ui| {
            match self.current_screen {
                Screen::Onboarding => {
                    // T059: Show onboarding wizard on first launch
                    if self.onboarding_screen.show(ui) {
                        // Onboarding complete - save state and navigate to home
                        save_onboarding_complete();

                        // Apply profile data from onboarding
                        let profile_data = self.onboarding_screen.get_profile_data();
                        if !profile_data.name.is_empty() {
                            self.profile.name = profile_data.name;
                        }
                        self.profile.weight_kg = profile_data.weight_kg as f32;
                        self.profile.ftp = profile_data.ftp;
                        if let Some(max_hr) = profile_data.max_hr {
                            self.profile.max_hr = Some(max_hr);
                        }

                        // Update metrics calculator with new FTP
                        self.metrics_calculator = MetricsCalculator::new(self.profile.ftp);

                        // Update settings screen with new profile
                        self.settings_screen = SettingsScreen::new(self.profile.clone());

                        self.navigate(Screen::Home);
                    }
                }
                Screen::Home => {
                    if let Some(next) = HomeScreen::show(ui) {
                        self.navigate(next);
                    }
                }
                Screen::SensorSetup => {
                    // Store previous scanning state to detect changes
                    let was_scanning = self.sensor_setup_screen.is_scanning;

                    // Show the sensor setup screen and handle navigation
                    let should_navigate = self.sensor_setup_screen.show(ui);

                    // Check if scanning state changed via UI
                    let is_scanning_now = self.sensor_setup_screen.is_scanning;
                    if !was_scanning && is_scanning_now {
                        // User clicked "Start Scanning"
                        self.start_sensor_discovery();
                    } else if was_scanning && !is_scanning_now {
                        // User clicked "Stop Scanning"
                        self.stop_sensor_discovery();
                    }

                    // Handle navigation after processing scanning state
                    if let Some(next) = should_navigate {
                        self.navigate(next);
                    }
                }
                Screen::WorkoutLibrary => {
                    ui.heading("Workout Library");
                    ui.label("Workout library - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::Ride => {
                    // Start free ride if coming from home
                    if self.ride_screen.recording_status
                        == rustride::recording::types::RecordingStatus::Idle
                    {
                        self.ride_screen.start_free_ride();
                        // T071/4.1: Start MQTT connection and fan controller when ride begins
                        self.start_mqtt_fan_control();
                    }

                    // T071/4.4: Update MQTT connection status for display
                    self.update_mqtt_status_on_ride_screen();

                    // T012/6.2: Update fan states on ride screen for UI display
                    self.update_fan_states_on_ride_screen();

                    // T012/6.2: Process any pending fan control actions from user interaction
                    if let Some(action) = self.ride_screen.take_pending_fan_action() {
                        self.process_fan_control_action(action);
                    }

                    // T043: Update incline controller with current gradient in World3D mode
                    if self.ride_screen.mode == rustride::ui::screens::ride::RideMode::World3D
                        && !self.ride_screen.is_paused
                    {
                        let delta_time = self.ride_screen.get_delta_time();
                        let gradient = self.ride_screen.get_gradient();
                        self.update_incline_from_gradient(gradient, delta_time);
                    }

                    if let Some(next) = self.ride_screen.show(ui) {
                        // T043: Check achievements before resetting ride screen
                        if next == Screen::RideSummary {
                            self.check_ride_achievements();
                        }
                        // T071/4.2: Stop MQTT fan control when ride ends
                        self.stop_mqtt_fan_control();
                        // Reset gradient controller when leaving ride
                        self.gradient_controller.reset();
                        // T135: Reset cadence fusion when ending ride
                        self.reset_cadence_fusion();
                        // Reset ride screen when leaving
                        self.ride_screen = RideScreen::new();
                        self.navigate(next);
                    }
                }
                Screen::RideSummary => {
                    ui.heading("Ride Summary");
                    ui.label("Ride summary - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::RideHistory => {
                    ui.heading("Ride History");
                    ui.label("Ride history - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::RideDetail => {
                    ui.heading("Ride Detail");
                    ui.label("Ride detail - coming soon");
                    if ui.button("Back").clicked() {
                        self.navigate(Screen::RideHistory);
                    }
                }
                Screen::Settings => {
                    use rustride::ui::screens::SettingsAction;

                    match self.settings_screen.show(ui) {
                        SettingsAction::Save => {
                            // Apply incline config changes to the controller
                            let incline_config = self.settings_screen.get_incline_config().clone();
                            self.incline_controller.set_config(incline_config.clone());
                            self.incline_controller.set_enabled(incline_config.enabled);

                            // Update gradient controller limits
                            self.gradient_controller = GradientController::with_settings(
                                incline_config.max_gradient,
                                incline_config.min_gradient,
                                0.3, // smoothing
                                0.5, // update interval
                            );

                            // T091: Save HID config to database
                            let hid_config = self.settings_screen.get_hid_config();
                            if let Some(ref db) = self.database {
                                let store = HardwareStore::new(db.connection());
                                if let Err(e) =
                                    save_hid_config_to_db(&store, &self.user_id, &hid_config)
                                {
                                    tracing::error!("Failed to save HID config to database: {}", e);
                                } else {
                                    tracing::info!("HID config saved to database");
                                }

                                // Update button mappings and open/close devices based on enabled status
                                for device_config in &hid_config.devices {
                                    let device_id = device_config.device_id;
                                    let is_open = self.hid_device_manager.is_open(&device_id);

                                    // Clear existing mappings for this device
                                    self.button_input_handler.clear_mappings(&device_id);

                                    if device_config.enabled {
                                        // Register new mappings if device is enabled
                                        if !device_config.mappings.is_empty() {
                                            let mappings: Vec<ButtonMapping> = device_config
                                                .mappings
                                                .iter()
                                                .map(|m| {
                                                    ButtonMapping::new(
                                                        device_id,
                                                        m.button_code,
                                                        m.action.clone(),
                                                    )
                                                })
                                                .collect();
                                            self.button_input_handler
                                                .register_mappings(&device_id, mappings);
                                        }

                                        // Open device if not already open
                                        if !is_open {
                                            let manager = self.hid_device_manager.clone();
                                            let reader = self.hid_input_reader.clone();
                                            let vendor_id = device_config.vendor_id;
                                            let product_id = device_config.product_id;
                                            let device_name = device_config.name.clone();
                                            let rt = self.tokio_runtime.clone();

                                            rt.spawn(async move {
                                                match manager.open_device(&device_id).await {
                                                    Ok(()) => {
                                                        tracing::info!(
                                                            "Opened device {} for button input",
                                                            device_name
                                                        );
                                                        reader
                                                            .register_device(
                                                                device_id, vendor_id, product_id,
                                                            )
                                                            .await;
                                                    }
                                                    Err(e) => {
                                                        tracing::warn!(
                                                            "Failed to open device {}: {}",
                                                            device_name,
                                                            e
                                                        );
                                                    }
                                                }
                                            });
                                        }
                                    } else if is_open {
                                        // Close device if it's open but now disabled
                                        let manager = self.hid_device_manager.clone();
                                        let reader = self.hid_input_reader.clone();
                                        let device_name = device_config.name.clone();
                                        let rt = self.tokio_runtime.clone();

                                        rt.spawn(async move {
                                            reader.unregister_device(&device_id).await;
                                            if let Err(e) = manager.close_device(&device_id).await {
                                                tracing::warn!(
                                                    "Failed to close device {}: {}",
                                                    device_name,
                                                    e
                                                );
                                            } else {
                                                tracing::info!(
                                                    "Closed device {} (disabled)",
                                                    device_name
                                                );
                                            }
                                        });
                                    }
                                }
                            }

                            tracing::info!(
                                "Settings saved. Incline mode: {}",
                                incline_config.enabled
                            );
                            self.navigate(Screen::Home);
                        }
                        SettingsAction::Cancel => {
                            // Reset settings screen to original values
                            self.settings_screen.reset();
                            self.navigate(Screen::Home);
                        }
                        SettingsAction::TestVoice(settings) => {
                            // Preview the selected voice with current settings
                            let tts = self.audio_engine.tts_provider();

                            // Apply the test settings
                            if let Some(ref voice_id) = settings.voice_id {
                                if let Err(e) = tts.set_voice(voice_id) {
                                    tracing::warn!("Failed to set voice for preview: {}", e);
                                }
                            }
                            tts.set_volume(settings.volume);
                            tts.set_rate(settings.rate);

                            // Speak the preview phrase
                            const PREVIEW_PHRASE: &str =
                                "This is how your voice alerts will sound.";
                            if let Err(e) = tts.speak(PREVIEW_PHRASE) {
                                tracing::warn!("Failed to preview voice: {}", e);
                            }
                        }
                        SettingsAction::ScanHidDevices => {
                            // T091: Scan for HID devices and update the settings screen
                            tracing::info!("Scanning for HID devices...");
                            let devices = self.hid_device_manager.scan_devices();
                            tracing::info!("Found {} HID device(s)", devices.len());
                            self.settings_screen.set_hid_devices(devices);
                        }
                        SettingsAction::StartLearningMode(device_id) => {
                            // T091: Start button learning mode for the specified device
                            tracing::info!(
                                "Starting button learning mode for device {:?}",
                                device_id
                            );

                            // Ensure the device is open so we can read button presses
                            if !self.hid_device_manager.is_open(&device_id) {
                                // Try to open the device
                                let manager = self.hid_device_manager.clone();
                                let reader = self.hid_input_reader.clone();
                                let rt = self.tokio_runtime.clone();

                                // Get device info for registration
                                if let Some(device) = self.hid_device_manager.get_device(&device_id)
                                {
                                    let vendor_id = device.vendor_id;
                                    let product_id = device.product_id;
                                    let device_name = device.name.clone();

                                    rt.spawn(async move {
                                        match manager.open_device(&device_id).await {
                                            Ok(()) => {
                                                tracing::info!(
                                                    "Opened device {} for learning mode",
                                                    device_name
                                                );
                                                // Register with input reader
                                                reader
                                                    .register_device(
                                                        device_id, vendor_id, product_id,
                                                    )
                                                    .await;
                                            }
                                            Err(e) => {
                                                tracing::error!(
                                                    "Failed to open device for learning mode: {}",
                                                    e
                                                );
                                            }
                                        }
                                    });
                                }
                            }

                            self.button_input_handler.start_learning_mode(&device_id);
                        }
                        SettingsAction::StopLearningMode => {
                            // T091: Stop button learning mode
                            tracing::info!("Stopping button learning mode");
                            self.button_input_handler.stop_learning_mode();
                        }
                        SettingsAction::TestMqttConnection(config) => {
                            // T071/4.3: Test MQTT broker connection
                            tracing::info!(
                                "Testing MQTT connection to {}:{}",
                                config.broker_host,
                                config.broker_port
                            );

                            // Spawn async task to test the connection
                            let handle = self.tokio_runtime.spawn(async move {
                                rustride::integrations::mqtt::test_mqtt_connection(&config).await
                            });
                            self.pending_mqtt_test = Some(handle);
                        }
                        SettingsAction::TestFan(profile, config) => {
                            // T012/6.3: Test fan by cycling through speeds
                            tracing::info!(
                                "Testing fan '{}' on topic '{}'",
                                profile.name,
                                profile.mqtt_topic
                            );

                            // Spawn async task to test the fan
                            let handle = self.tokio_runtime.spawn(async move {
                                rustride::integrations::mqtt::test_fan(&config, &profile, None)
                                    .await
                            });
                            self.pending_fan_test = Some(handle);
                        }
                        SettingsAction::None => {}
                        SettingsAction::TestAudio(_test_type) => {
                            // TODO: Play test audio sound
                        }
                        SettingsAction::AudioConfigChanged(_config) => {
                            // TODO: Save audio config
                        }
                        SettingsAction::NavigateToStravaSettings => {
                            // Navigate to Strava settings screen
                            self.navigate(Screen::StravaSettings);
                        }
                        SettingsAction::NavigateToTrainingPeaksSettings => {
                            // Navigate to TrainingPeaks settings screen
                            self.navigate(Screen::TrainingPeaksSettings);
                        }
                        SettingsAction::NavigateToGarminSettings => {
                            // Navigate to Garmin Connect settings screen
                            self.navigate(Screen::GarminSettings);
                        }
                        SettingsAction::AutoDetectWeatherLocation => {
                            // No geolocation provider is wired up yet.
                            self.settings_screen.set_geolocation_error(
                                "Automatic location detection is not available yet. \
                                 Enter latitude and longitude manually."
                                    .to_string(),
                            );
                        }
                        SettingsAction::SaveWeatherApiKey(api_key) => {
                            let result = self
                                .settings_screen
                                .weather_credential_store()
                                .save_api_key(&api_key);
                            match result {
                                Ok(()) => self.settings_screen.set_weather_api_key_saved(),
                                Err(e) => self
                                    .settings_screen
                                    .set_weather_api_key_error(format!("Failed to save: {}", e)),
                            }
                        }
                        SettingsAction::ClearWeatherApiKey => {
                            let result = self
                                .settings_screen
                                .weather_credential_store()
                                .clear_api_key();
                            match result {
                                Ok(()) => self.settings_screen.set_weather_api_key_cleared(),
                                Err(e) => self
                                    .settings_screen
                                    .set_weather_api_key_error(format!("Failed to clear: {}", e)),
                            }
                        }
                    }
                }
                Screen::GarminSettings => {
                    // T016/5.5: Refresh Garmin settings state from stored credentials
                    // This ensures connection status, profile, and pending uploads are up to date
                    self.refresh_garmin_settings_state();

                    // T016: Garmin Connect settings screen
                    let (next_screen, action) = self.garmin_settings_screen.show(ui);

                    // Handle navigation
                    if let Some(screen) = next_screen {
                        self.navigate(screen);
                    }

                    // Handle actions (Connect, Disconnect, ToggleAutoSync are handled in subsequent subtasks)
                    match action {
                        GarminSettingsAction::None | GarminSettingsAction::Back => {
                            // Back is already handled via next_screen navigation
                        }
                        GarminSettingsAction::Connect => {
                            // T016/5.2: Start OAuth flow for Garmin Connect
                            tracing::info!("Starting Garmin Connect OAuth flow");

                            // Set UI state to connecting
                            self.garmin_settings_screen
                                .set_connection_state(GarminConnectionState::Connecting);

                            // Spawn async task to start OAuth authorization
                            let oauth_handler = self.oauth_handler.clone();
                            let handle = self.tokio_runtime.spawn(async move {
                                match oauth_handler
                                    .start_authorization(SyncPlatform::GarminConnect)
                                    .await
                                {
                                    Ok(auth_url) => {
                                        tracing::info!(
                                            "Garmin OAuth authorization URL generated: {}",
                                            auth_url.url
                                        );

                                        // Open browser to authorization URL
                                        if let Err(e) = open::that(&auth_url.url) {
                                            tracing::error!(
                                                "Failed to open browser for Garmin OAuth: {}",
                                                e
                                            );
                                            return Err(format!("Failed to open browser: {}", e));
                                        }

                                        tracing::info!(
                                            "Browser opened for Garmin Connect authorization"
                                        );
                                        Ok(auth_url.url)
                                    }
                                    Err(e) => {
                                        tracing::error!("Failed to start Garmin OAuth flow: {}", e);
                                        Err(format!("OAuth error: {}", e))
                                    }
                                }
                            });

                            self.pending_garmin_oauth = Some(handle);
                        }
                        GarminSettingsAction::Disconnect => {
                            // T016/5.3: Disconnect from Garmin Connect
                            tracing::info!("Disconnecting from Garmin Connect");

                            // Set UI state to disconnecting
                            self.garmin_settings_screen
                                .set_connection_state(GarminConnectionState::Disconnecting);

                            // Spawn async task to revoke authorization
                            let oauth_handler = self.oauth_handler.clone();
                            let handle = self.tokio_runtime.spawn(async move {
                                match oauth_handler.revoke(SyncPlatform::GarminConnect).await {
                                    Ok(()) => {
                                        tracing::info!(
                                            "Garmin Connect authorization revoked successfully"
                                        );
                                        Ok(())
                                    }
                                    Err(e) => {
                                        tracing::error!(
                                            "Failed to revoke Garmin Connect authorization: {}",
                                            e
                                        );
                                        Err(format!("Disconnect error: {}", e))
                                    }
                                }
                            });

                            self.pending_garmin_disconnect = Some(handle);
                        }
                        GarminSettingsAction::ToggleAutoSync(enabled) => {
                            // T016/5.4: Handle auto-sync toggle for Garmin Connect
                            tracing::info!(
                                "Garmin Connect auto-sync {}",
                                if enabled { "enabled" } else { "disabled" }
                            );

                            // Update the screen's config with the new auto_sync setting
                            // The UI already updated self.config.auto_sync, but we ensure consistency
                            let mut config = self.garmin_settings_screen.config.clone();
                            config.auto_sync = enabled;
                            self.garmin_settings_screen.set_config(config);

                            // Note: Persistence to sync service will be handled in subtask 5.5
                            // when the sync service is fully integrated with the app
                        }
                    }
                }
                Screen::StravaSettings => {
                    // TODO: Strava settings screen - to be implemented
                    ui.heading("Strava Settings");
                    ui.label("Strava settings - coming soon");
                    if ui.button("<- Back to Settings").clicked() {
                        self.navigate(Screen::Settings);
                    }
                }
                Screen::TrainingPeaksSettings => {
                    // TODO: TrainingPeaks settings screen - to be implemented
                    ui.heading("TrainingPeaks Settings");
                    ui.label("TrainingPeaks settings - coming soon");
                    if ui.button("<- Back to Settings").clicked() {
                        self.navigate(Screen::Settings);
                    }
                }
                Screen::WorldSelect => {
                    if let Some((next, _selection)) = self.world_select_screen.show(ui) {
                        // TODO: Pass selection to ride screen when starting 3D ride
                        self.navigate(next);
                    }
                }
                Screen::Avatar => {
                    if let Some((next, _config)) = self.avatar_screen.show(ui) {
                        // TODO: Save avatar config to database
                        self.navigate(next);
                    }
                }
                Screen::Analytics => {
                    self.analytics_screen.show(ui);
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::RouteImport => {
                    ui.heading("Import Route");
                    ui.label("Route import - coming soon");
                    ui.label("Supported formats: GPX, FIT, TCX");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::RouteBrowser => {
                    ui.heading("Route Library");
                    ui.label("Route browser - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::GroupRide => {
                    ui.heading("Group Ride");
                    ui.label("LAN Group Rides - coming soon");
                    ui.label("Discover and join other riders on your local network.");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::Leaderboard => {
                    ui.heading("Leaderboards");
                    ui.label("Segment leaderboards - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::Challenges => {
                    ui.heading("Challenges");
                    ui.label("Training challenges - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::ActivityFeed => {
                    ui.heading("Activity Feed");
                    ui.label("Activity feed from LAN peers - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::Clubs => {
                    ui.heading("Clubs");
                    ui.label("Club management - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::RaceLobby => {
                    ui.heading("Virtual Racing");
                    ui.label("Virtual race events - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::RiderProfile => {
                    ui.heading("My Profile");
                    ui.label("Rider profile - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::Streaming => {
                    ui.heading("External Display");
                    ui.label("Streaming screen - requires full integration");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::Achievements => {
                    ui.heading("Achievements");
                    ui.label("Achievement gallery - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::PowerProfile => {
                    ui.heading("Power Profile");
                    ui.label("4D Power profiling - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::Career => {
                    ui.heading("Career Progress");
                    ui.label("Career progression with level unlocks - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::Rewards => {
                    ui.heading("Rewards Gallery");
                    ui.label("Cosmetic rewards gallery - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
                Screen::TrainingPlans => {
                    ui.heading("Training Plans");
                    ui.label("Training plans browser - coming soon");
                    if ui.button("Back to Home").clicked() {
                        self.navigate(Screen::Home);
                    }
                }
            }
        });

        // Status bar at bottom
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("v{}", env!("CARGO_PKG_VERSION")));
                ui.separator();
                ui.label(&self.sensor_status);
            });
        });

        // T043: Achievement notification overlay (shown on top of other UI)
        egui::Area::new(egui::Id::new("achievement_notification_area"))
            .anchor(egui::Align2::RIGHT_TOP, [-16.0, 60.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                self.achievement_notification_widget
                    .show(ui, &mut self.achievement_notification_queue);
            });

        // Request repaint if notifications are animating
        if self.achievement_notification_queue.current().is_some() {
            ctx.request_repaint();
        }

        // Crash recovery dialog (shown on top of everything)
        self.render_recovery_dialog(ctx);
    }

    /// T050/T018: Handle application exit - gracefully stop companion server and voice engine.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // T018: Stop voice engine if running
        #[cfg(feature = "voice-control")]
        if let Some(ref engine) = self.voice_engine {
            tracing::info!("Stopping voice engine...");
            if let Err(e) = engine.stop() {
                // May already be stopped or in error state
                tracing::debug!("Voice engine stop result: {}", e);
            } else {
                tracing::info!("Voice engine stopped");
            }
        }

        // Stop companion server if running
        if let Some(ref server) = self.companion_server {
            let server = Arc::clone(server);
            let rt = self.tokio_runtime.clone();

            // Block on stopping the server to ensure clean shutdown
            rt.block_on(async move {
                if server.is_running() {
                    tracing::info!("Stopping companion server...");
                    if let Err(e) = server.stop().await {
                        tracing::error!("Error stopping companion server: {}", e);
                    } else {
                        tracing::info!("Companion server stopped");
                    }
                }
            });
        }
    }
}

/// T059: Load onboarding state from storage.
///
/// In a real implementation, this would read from the database.
/// For now, returns default state which triggers onboarding on first launch.
fn load_onboarding_state() -> OnboardingState {
    // Check if a marker file exists to determine if onboarding was completed
    let data_dir = rustride::storage::config::get_data_dir();
    let onboarding_marker = data_dir.join("onboarding_complete");

    if onboarding_marker.exists() {
        OnboardingState {
            completed: true,
            current_step: rustride::onboarding::OnboardingStep::Complete,
            skipped: false,
            completed_steps: rustride::onboarding::OnboardingStep::all().to_vec(),
        }
    } else {
        OnboardingState::default()
    }
}

/// T059: Save onboarding state to storage.
///
/// Marks onboarding as complete by creating a marker file.
fn save_onboarding_complete() {
    let data_dir = rustride::storage::config::get_data_dir();
    if std::fs::create_dir_all(&data_dir).is_ok() {
        let marker = data_dir.join("onboarding_complete");
        let _ = std::fs::write(marker, "1");
    }
}
